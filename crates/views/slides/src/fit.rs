//! Размер фигуры следует за текстом, а текст — за размером фигуры.

use egui::{Context, vec2};
use ro_slides::shapes::Theme;
use ro_slides::{
    Anchor, EMU_PER_POINT, Operation, Presentation, Shape, SlidesTransaction, TextPlace,
};
use ro_view_kit::Fonts;

use crate::body::{Shaper, Text};
use crate::grid::Grid;

/// Ступени сжатия, которыми пользуется PowerPoint: кегль и интервал.
const STEPS: [(u32, u32); 13] = [
    (0, 0),
    (0, 10_000),
    (7_500, 10_000),
    (7_500, 20_000),
    (15_000, 20_000),
    (22_500, 20_000),
    (30_000, 20_000),
    (37_500, 20_000),
    (45_000, 20_000),
    (52_500, 20_000),
    (60_000, 20_000),
    (67_500, 20_000),
    (75_000, 20_000),
];

/// Дополняет правку текста: надпись становится выше, строка таблицы
/// раздвигается, текст заполнителя сжимается. Отменяется всё одним шагом.
pub(crate) fn fit(
    ctx: &Context,
    fonts: &mut Fonts,
    deck: &Presentation,
    mut edit: SlidesTransaction,
) -> SlidesTransaction {
    let Some((place, shape)) = edited(deck, &edit) else {
        return edit;
    };
    let Ok(slide) = deck.slide(place.slide) else {
        return edit;
    };
    let theme = &*deck.theme(slide);
    let mut output = shape.clone();
    // Один пункт — одна точка: размеры не зависят от масштаба окна.
    let mut shaper = Shaper {
        ctx,
        fonts,
        theme,
        scale: 1.0,
        number: 0,
    };
    let points = |emu: i64| (emu as f64 / EMU_PER_POINT as f64) as f32;
    let emu = |points: f32| (f64::from(points) * EMU_PER_POINT as f64).round() as i64;
    if let Some(table) = &mut output.table {
        let grid = Grid::new(&mut shaper, deck, slide, table, points(shape.frame.width));
        for (row, edges) in table.rows.iter_mut().zip(grid.rows.windows(2)) {
            row.height = row.height.max(emu(edges[1] - edges[0]));
        }
        output.frame.height = table.rows.iter().map(|row| row.height).sum();
    } else if shape.body.grows {
        let height = emu(height(&mut shaper, theme, &shape));
        let extra = height - shape.frame.height;
        output.frame.height = height;
        output.frame.y -= match shape.anchor {
            Anchor::Top => 0,
            Anchor::Middle => extra / 2,
            Anchor::Bottom => extra,
        };
        output.own.frame = true;
    } else if shape.shrinks {
        let room = points(shape.frame.height);
        let fits = |shaper: &mut Shaper<'_>, shrink| {
            let own = Shape {
                shrink,
                ..shape.clone()
            };
            height(shaper, theme, &own) <= room + 0.5
        };
        let found = STEPS.into_iter().find(|step| fits(&mut shaper, *step));
        output.shrink = found.unwrap_or(STEPS[STEPS.len() - 1]);
    }
    if output != shape {
        edit.operations.push(Operation::ReplaceShape {
            slide: place.slide,
            shape: Box::new(output),
        });
    }
    edit
}

fn height(shaper: &mut Shaper<'_>, _: &Theme, shape: &Shape) -> f32 {
    let width = (shape.frame.width as f64 / EMU_PER_POINT as f64) as f32;
    let text = Text::of(shape);
    text.map_or(0.0, |text| shaper.body(&text, vec2(width, 0.0)).height)
}

/// Фигура с уже изменённым текстом.
fn edited(deck: &Presentation, edit: &SlidesTransaction) -> Option<(TextPlace, Shape)> {
    let [
        Operation::ReplaceParagraphs {
            place,
            first,
            count,
            with,
        },
        ..,
    ] = edit.operations.as_slice()
    else {
        return None;
    };
    let mut shape = deck.shape(place.slide, place.shape).ok()?.clone();
    let text = match place.cell {
        Some((row, column)) => {
            let row = shape.table.as_mut()?.rows.get_mut(row)?;
            &mut row.cells.get_mut(column)?.text
        }
        None => shape.text.as_mut()?,
    };
    if first + count > text.len() {
        return None;
    }
    text.splice(*first..first + count, with.iter().cloned());
    Some((*place, shape))
}
