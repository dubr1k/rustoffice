//! Рисунки и диаграммы поверх листа.

use std::sync::Arc;

use ro_codecs::xml::NodeId;
use ro_codecs::{base64, raster};
use ro_i18n::Phrase;
use ro_ledger::Sheet;
use ro_odf::Scope;
use ro_odf::units::{crop, points};
use ro_sheets::{
    ChartAnchor, ChartId, ChartObject, Corner, PictureData, PictureId, Placement, SheetPicture,
};

use super::Reader;
use crate::formula;

const SHAPES: Phrase = Phrase::new(
    "Фигуры, надписи и вложенные объекты не перенесены",
    "Shapes, text boxes and embedded objects were not carried over",
);
const FORMATS: Phrase = Phrase::new(
    "Часть рисунков не перенесена: они лежат в другом файле или не в PNG и JPEG",
    "Some pictures were not carried over: they are in another file or not in PNG or JPEG",
);

/// Глубже настоящие группы не вкладывают.
const MAX_DEPTH: usize = 16;

/// Где лежит объект.
#[derive(Clone, Copy)]
struct Base {
    /// Ячейка, от угла которой отсчитан отступ.
    corner: Corner,
    is_fixed: bool,
}

impl Reader<'_> {
    pub(super) fn drawings(&mut self, table: NodeId, sheet: &mut Sheet) {
        let part = self.part;
        if let Some(shapes) = part.child(table, "table:shapes") {
            let base = Base {
                corner: Corner::default(),
                is_fixed: true,
            };
            for node in part.elements(shapes) {
                self.shape(node, base, sheet, 0);
            }
        }
        let mut row = 0_u32;
        self.anchored(table, &mut row, sheet);
    }

    /// Объекты внутри ячеек. Номера строк и столбцов считаются заново: повторы
    /// уже проверены при чтении ячеек.
    fn anchored(&mut self, node: NodeId, row: &mut u32, sheet: &mut Sheet) {
        let part = self.part;
        for child in part.elements(node) {
            let ("table", name) = part.name(child) else {
                continue;
            };
            if matches!(name, "table-rows" | "table-header-rows" | "table-row-group") {
                self.anchored(child, row, sheet);
                continue;
            }
            if name != "table-row" {
                continue;
            }
            let repeated = |node: NodeId, name: &str| {
                let count = part.number(node, name).unwrap_or(1);
                count.clamp(1, i64::from(ro_calc::MAX_ROWS)) as u32
            };
            let mut column = 0_u32;
            for cell in part.elements(child) {
                for inner in part.elements(cell) {
                    if part.name(inner).0 != "draw" {
                        continue;
                    }
                    let place = ro_calc::Cell::new(
                        (*row).min(ro_calc::MAX_ROWS - 1),
                        column.min(ro_calc::MAX_COLUMNS - 1),
                    );
                    let base = Base {
                        corner: Corner {
                            cell: place,
                            ..Corner::default()
                        },
                        is_fixed: false,
                    };
                    self.shape(inner, base, sheet, 0);
                }
                column = column.saturating_add(repeated(cell, "table:number-columns-repeated"));
            }
            *row = row.saturating_add(repeated(child, "table:number-rows-repeated"));
        }
    }

    fn shape(&mut self, node: NodeId, base: Base, sheet: &mut Sheet, depth: usize) {
        let part = self.part;
        match part.name(node) {
            ("draw", "frame") => self.frame(node, base, sheet),
            ("draw", "a" | "g") if depth < MAX_DEPTH => {
                if part.name(node).1 == "g" {
                    self.notice(Phrase::new(
                        "Группы рисунков разобраны на части",
                        "Picture groups were split into parts",
                    ));
                }
                for child in part.elements(node) {
                    self.shape(child, base, sheet, depth + 1);
                }
            }
            ("draw", _) => self.notice(SHAPES),
            _ => {}
        }
    }

    fn frame(&mut self, node: NodeId, base: Base, sheet: &mut Sheet) {
        let part = self.part;
        let length = |name: &str| part.attribute(node, name).as_deref().and_then(points);
        let (left, top) = sheet.point(&base.corner);
        let shift = (
            length("svg:x").unwrap_or(0.0),
            length("svg:y").unwrap_or(0.0),
        );
        let from = sheet.corner(left + shift.0, top + shift.1);
        let end = part.attribute(node, "table:end-cell-address");
        let end = end.as_deref().and_then(formula::address::cell);
        let sized = |width: f64, height: f64| ChartAnchor::Sized {
            from,
            width: length("svg:width").unwrap_or(width).clamp(1.0, 20_000.0),
            height: length("svg:height").unwrap_or(height).clamp(1.0, 20_000.0),
        };
        let place = |usual: (f64, f64)| match end {
            Some((_, cell)) if !base.is_fixed => {
                let to = Corner {
                    cell,
                    x: length("table:end-x").unwrap_or(0.0),
                    y: length("table:end-y").unwrap_or(0.0),
                };
                (ChartAnchor::Cells { from, to }, Placement::MoveAndSize)
            }
            _ if base.is_fixed => (sized(usual.0, usual.1), Placement::Fixed),
            _ => (sized(usual.0, usual.1), Placement::Move),
        };
        let name = part.attribute(node, "draw:name").unwrap_or_default();
        if let Some(object) = part.child(node, "draw:object") {
            let address = part.attribute(object, "xlink:href");
            let chart = address
                .and_then(|address| self.file.object(&address))
                .and_then(|(part, styles)| {
                    ro_odf_chart::read(&part, &styles, &formula::address::to_excel)
                });
            if let Some(chart) = chart {
                let (anchor, placement) = place((360.0, 216.0));
                sheet.extras.charts.push(ChartObject {
                    id: ChartId::default(),
                    name,
                    anchor,
                    placement,
                    chart,
                    pivot: None,
                    origin: None,
                    place: None,
                });
                return;
            }
        }
        if part.child(node, "draw:text-box").is_some() {
            return self.notice(SHAPES);
        }
        let mut images = part.children(node, "draw:image");
        let found = images.find_map(|image| self.data(image));
        let Some((data, extension)) = found else {
            return self.notice(match part.child(node, "draw:image") {
                Some(_) => FORMATS,
                None => SHAPES,
            });
        };
        let natural = raster::pixels(&data).map(|(width, height)| {
            // Точек на дюйм по умолчанию 96.
            (f64::from(width) * 0.75, f64::from(height) * 0.75)
        });
        let natural = natural.unwrap_or((96.0, 96.0));
        let (anchor, placement) = place(natural);
        let words = ["svg:desc", "svg:title"];
        let mut words = words.iter().filter_map(|name| part.child(node, name));
        let style = part.attribute(node, "draw:style-name");
        let look = self
            .file
            .styles
            .look(Scope::Content, "graphic", style.as_deref());
        let clip = look.get("graphic", "fo:clip").unwrap_or_default();
        let mirror = look.get("graphic", "style:mirror").unwrap_or_default();
        let number = sheet.extras.pictures.len() + 1;
        sheet.extras.pictures.push(SheetPicture {
            id: PictureId::default(),
            name: match name.is_empty() {
                true => format!("Picture {number}"),
                false => name,
            },
            description: words
                .next()
                .map_or_else(String::new, |node| part.text(node).trim().to_owned()),
            anchor,
            placement,
            crop: crop(clip, natural),
            rotation: 0,
            flips: (mirror.contains("horizontal"), mirror.contains("vertical")),
            resource: format!("new/{}-{number}.{extension}", self.ledger.sheets.len() + 1),
            data: Some(PictureData(data)),
            origin: None,
        });
    }

    fn data(&self, image: NodeId) -> Option<(Arc<[u8]>, &'static str)> {
        let part = self.part;
        let data: Arc<[u8]> = match part.child(image, "office:binary-data") {
            Some(inner) => base64::decode(&part.text(inner))?.into(),
            None => {
                let address = part.attribute(image, "xlink:href")?;
                self.file.resource(&address)?.into()
            }
        };
        let extension = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else if data.starts_with(&[255, 216, 255]) {
            "jpeg"
        } else {
            return None;
        };
        Some((data, extension))
    }
}
