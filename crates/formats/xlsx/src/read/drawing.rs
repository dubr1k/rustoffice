//! Объекты поверх листа: диаграммы, рисунки, фигуры, надписи и схемы. Остальное
//! сохраняется.

use std::sync::Arc;

use ro_calc::{Cell, SheetId};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::{Palette, Styles, chart};
use ro_i18n::Phrase;
use ro_opc::{Package, ns};
use ro_sheets::{
    ChartAnchor, ChartId, ChartObject, Corner, FigureId, PictureId, Placement, SheetFigure,
    SheetPicture, SlicerId, Workbook,
};

use super::number;
use crate::XlsxError;

pub(crate) const SHEET_DRAWING: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
/// Английских метрических единиц в пункте.
pub(crate) const EMU: f64 = 12_700.0;

pub(super) fn read(
    package: &Package,
    sheet_part: &str,
    sheet: SheetId,
    (palette, styles): (&Palette, &Styles),
    workbook: &mut Workbook,
    notices: &mut Vec<Phrase>,
) -> Result<(), XlsxError> {
    let Some(part) = package.related(sheet_part, "drawing")? else {
        return Ok(());
    };
    if !package.contains(&part) {
        return Ok(());
    }
    let tree = package.xml(&part)?;
    let relationships = package.relationships(&part)?;
    let mut next = workbook.free_chart();
    let known = workbook.layouts.iter().flat_map(|layout| &layout.pictures);
    let mut picture = known.map(|own| own.id.0).max().unwrap_or(0);
    let mut figure = workbook.free_figure();
    let (mut charts, mut pictures) = (Vec::new(), Vec::new());
    let mut figures = Vec::new();
    let mut slicers = Vec::new();
    let mut buttons = super::slicers::Buttons::read(package, sheet_part, workbook)?;
    let mut slicer = workbook
        .slicers()
        .map(|(_, own)| own.id.0)
        .max()
        .unwrap_or(0);
    let resource = |id: &str| {
        let mut all = relationships.iter();
        let found = all.find(|known| known.id == id && !known.is_external())?;
        Some(found.target.clone())
    };
    let diagrams = ro_drawing::diagram::Store::new(package, &relationships);
    for (index, node) in tree.elements(tree.root()).enumerate() {
        let Some(anchor) = anchor(&tree, node) else {
            continue;
        };
        if let Some(own) = buttons.take(&tree, node) {
            slicer += 1;
            slicers.push(ro_sheets::Slicer {
                id: SlicerId(slicer),
                anchor,
                placement: placement(&tree, node),
                origin: Some(index),
                ..own
            });
            continue;
        }
        if let Some(raw) = super::pictures::picture(&tree, node) {
            let image = relationships.iter().find(|known| known.id == raw.image);
            picture += 1;
            pictures.push(SheetPicture {
                id: PictureId(picture),
                name: raw.name,
                description: raw.description,
                anchor,
                placement: placement(&tree, node),
                crop: raw.crop,
                rotation: raw.rotation,
                flips: raw.flips,
                resource: image.map(|known| known.target.clone()).unwrap_or_default(),
                data: None,
                origin: Some(index),
            });
            continue;
        }
        let target = tree
            .descendants_named(node, ns::CHART, "chart")
            .find_map(|chart| tree.attribute_ns(chart, ns::REL, "id"))
            .and_then(|id| relationships.iter().find(|known| known.id == id));
        let Some(target) = target.filter(|known| package.contains(&known.target)) else {
            if let Some(raw) =
                super::figures::figure(&tree, node, styles, &resource, (&diagrams, extent(&anchor)))
            {
                figures.push(SheetFigure {
                    id: FigureId(figure),
                    name: raw.name,
                    description: raw.description,
                    anchor,
                    placement: placement(&tree, node),
                    art: raw.art,
                    origin: Some(index),
                });
                figure += 1;
                continue;
            }
            notices.push(Phrase::new(
                "Часть объектов на листах сохраняется, но не показывается",
                "Some objects on sheets are preserved but not shown",
            ));
            continue;
        };
        let name = tree
            .descendants_named(node, SHEET_DRAWING, "cNvPr")
            .find_map(|node| tree.attribute(node, "name"))
            .unwrap_or_default();
        let own = package.xml(&target.target)?;
        let Some(mut chart) = chart::read(&own, palette) else {
            notices.push(Phrase::new(
                "Часть диаграмм неизвестного вида сохраняется, но не показывается",
                "Some charts of an unknown kind are preserved but not shown",
            ));
            continue;
        };
        let pivot = chart::pivot_source(&own);
        let pivot = pivot.and_then(|text| workbook.pivot_by_source(&text));
        // Подписи нескольких уровней файл хранит особой записью, вместо неё
        // служат подписи самой сводной.
        let labels = pivot.and_then(|id| workbook.pivot_categories(id));
        for series in &mut chart.series {
            if labels.is_some() && series.categories.formula.is_none() {
                series.categories.formula.clone_from(&labels);
            }
        }
        charts.push(ChartObject {
            id: ChartId(next),
            name: name.into_owned(),
            anchor,
            placement: placement(&tree, node),
            chart,
            pivot,
            origin: Some(Arc::from(target.target.as_str())),
            place: Some(index),
        });
        next += 1;
    }
    if let Some(layout) = workbook
        .layouts
        .iter_mut()
        .find(|layout| layout.id == sheet)
    {
        layout.slicers = slicers;
        layout.charts = charts;
        layout.pictures = pictures;
        layout.figures = figures;
    }
    Ok(())
}

/// Рамка объекта в EMU. Размер по ячейкам посчитает сам Excel.
pub(crate) fn extent(anchor: &ChartAnchor) -> Option<(i64, i64)> {
    let emu = |points: f64| (points * EMU).round() as i64;
    match anchor {
        ChartAnchor::Sized { width, height, .. } => Some((emu(*width), emu(*height))),
        ChartAnchor::Cells { .. } => None,
    }
}

pub(crate) fn placement(tree: &XmlTree, node: NodeId) -> Placement {
    match (
        tree.local_name(node),
        tree.attribute(node, "editAs").as_deref(),
    ) {
        ("absoluteAnchor", _) | (_, Some("absolute")) => Placement::Fixed,
        ("oneCellAnchor", _) | (_, Some("oneCell")) => Placement::Move,
        _ => Placement::MoveAndSize,
    }
}

/// Угол объекта: ячейка и отступ от её края.
pub(crate) fn corner(tree: &XmlTree, anchor: NodeId, name: &str) -> Option<Corner> {
    let node = tree.child(anchor, SHEET_DRAWING, name)?;
    let value = |name: &str| {
        let child = tree.child(node, SHEET_DRAWING, name)?;
        tree.text(child).trim().parse::<f64>().ok()
    };
    Some(Corner {
        cell: Cell::new(value("row")? as u32, value("col")? as u32),
        x: value("colOff").unwrap_or(0.0) / EMU,
        y: value("rowOff").unwrap_or(0.0) / EMU,
    })
}

fn anchor(tree: &XmlTree, node: NodeId) -> Option<ChartAnchor> {
    let corner = |name: &str| corner(tree, node, name);
    let size = || {
        let node = tree.child(node, SHEET_DRAWING, "ext")?;
        Some((
            number::<f64>(tree, node, "cx")? / EMU,
            number::<f64>(tree, node, "cy")? / EMU,
        ))
    };
    match tree.local_name(node) {
        "twoCellAnchor" => Some(ChartAnchor::Cells {
            from: corner("from")?,
            to: corner("to")?,
        }),
        "oneCellAnchor" => {
            let (width, height) = size()?;
            Some(ChartAnchor::Sized {
                from: corner("from")?,
                width,
                height,
            })
        }
        "absoluteAnchor" => {
            let (width, height) = size()?;
            let at = tree.child(node, SHEET_DRAWING, "pos")?;
            let from = Corner {
                cell: Cell::default(),
                x: number::<f64>(tree, at, "x")? / EMU,
                y: number::<f64>(tree, at, "y")? / EMU,
            };
            Some(ChartAnchor::Sized {
                from,
                width,
                height,
            })
        }
        _ => None,
    }
}
