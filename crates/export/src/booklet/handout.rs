//! Раздаточные материалы: несколько слайдов на листе A4 или слайд с заметками.

use egui::text::LayoutJob;
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use ro_paper::{Heading, Leaf, Spot};
use ro_slides::Presentation;
use ro_slides_view::SlidePages;

use super::slides::links;
use super::{Sewn, Shop};
use crate::{ExportError, Layout};

const PAPER: Vec2 = vec2(595.28, 841.89);
const MARGIN: f32 = 40.0;
/// Место под название сверху и номер листа снизу.
const BAND: f32 = 24.0;
const GAP: f32 = 18.0;
const SMALL: f32 = 9.0;
const TEXT: f32 = 12.0;
/// Линий для записей рядом со слайдом.
const LINES: usize = 7;
const FRAME: Stroke = Stroke {
    width: 0.5,
    color: Color32::GRAY,
};

/// Слайд на листе.
struct Cell {
    slide: usize,
    /// Место слайда без искажения пропорций.
    rect: Rect,
    /// Место для записей от руки.
    lines: Option<Rect>,
}

/// Один лист.
#[derive(Default)]
struct Sheet {
    cells: Vec<Cell>,
    /// Готовые строки заметок и место, с которого они начинаются.
    notes: Option<(Pos2, String)>,
}

fn room() -> Rect {
    let page = Rect::from_min_size(Pos2::ZERO, PAPER);
    page.shrink2(vec2(MARGIN, MARGIN + BAND))
}

/// Вписывает слайд в отведённое место посередине.
fn fit(size: (f32, f32), place: Rect) -> Rect {
    let size = vec2(size.0.max(1.0), size.1.max(1.0));
    let scale = (place.width() / size.x).min(place.height() / size.y);
    Rect::from_center_size(place.center(), size * scale)
}

pub(super) fn sew<'a>(
    shop: &mut Shop<'_>,
    deck: &Presentation,
    resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    chosen: &[usize],
) -> Result<Sewn, ExportError> {
    let size = SlidePages::size(deck);
    let sheets = match shop.order.layout {
        Layout::Handout(columns, rows) => grid(size, chosen, (columns.into(), rows.into())),
        _ => notes(shop, deck, chosen)?,
    };
    let places: Vec<(usize, usize, Rect)> = sheets
        .iter()
        .enumerate()
        .flat_map(|(leaf, sheet)| {
            let cells = sheet.cells.iter();
            cells.map(move |cell| (cell.slide, leaf, cell.rect))
        })
        .collect();
    let spot = |slide: usize| {
        let found = places.iter().find(|place| place.0 == slide);
        found.map(|(_, leaf, rect)| Spot {
            leaf: *leaf,
            top: rect.top(),
        })
    };
    let mut pages = SlidePages::default();
    let mut sewn = Sewn::default();
    for (index, sheet) in sheets.iter().enumerate() {
        shop.step(index, sheets.len())?;
        let (kit, title) = (&mut shop.kit, shop.title.as_str());
        let mut leaf: Leaf = shop.press.leaf(PAPER.into(), |ui| {
            for cell in &sheet.cells {
                let place = (cell.rect.min, cell.rect.width() / size.0.max(1.0));
                pages.draw(ui, kit, (deck, &deck.slides[cell.slide]), place, resource);
                frame(ui, cell);
            }
            if let Some((place, text)) = &sheet.notes {
                let font = FontId::proportional(TEXT);
                let painter = ui.painter();
                painter.text(*place, Align2::LEFT_TOP, text, font, Color32::BLACK);
            }
            furniture(ui, title, index + 1);
        })?;
        for cell in &sheet.cells {
            let scale = cell.rect.width() / size.0.max(1.0);
            let place = |rect: Rect| {
                let min = cell.rect.min + rect.min.to_vec2() * scale;
                Rect::from_min_size(min, rect.size() * scale)
            };
            leaf.links.extend(links(deck, cell.slide, place, spot));
            sewn.outline.push(Heading {
                level: 0,
                text: deck.slides[cell.slide].title(),
                spot: Spot {
                    leaf: index,
                    top: cell.rect.top(),
                },
            });
        }
        sewn.leaves.push(leaf);
    }
    sewn.numbers = (0..sheets.len()).collect();
    Ok(sewn)
}

fn grid(size: (f32, f32), chosen: &[usize], (columns, rows): (usize, usize)) -> Vec<Sheet> {
    let room = room();
    // Рядом с тремя слайдами остаётся половина листа для записей.
    let has_lines = (columns, rows) == (1, 3);
    let across = if has_lines { 2 } else { columns };
    let gaps = vec2(across as f32 - 1.0, rows as f32 - 1.0) * GAP;
    let cell = (room.size() - gaps) / vec2(across as f32, rows as f32);
    let place = |column: usize, row: usize| {
        let shift = (cell + Vec2::splat(GAP)) * vec2(column as f32, row as f32);
        Rect::from_min_size(room.min + shift, cell)
    };
    let sheets = chosen.chunks(columns * rows).map(|slides| {
        let cells = slides.iter().enumerate().map(|(index, slide)| {
            let (column, row) = (index % columns, index / columns);
            Cell {
                slide: *slide,
                rect: fit(size, place(column, row)),
                lines: has_lines.then(|| place(1, row)),
            }
        });
        Sheet {
            cells: cells.collect(),
            notes: None,
        }
    });
    sheets.collect()
}

/// Слайд сверху, заметки под ним. Длинные заметки продолжаются на следующих
/// листах.
fn notes(
    shop: &mut Shop<'_>,
    deck: &Presentation,
    chosen: &[usize],
) -> Result<Vec<Sheet>, ExportError> {
    let room = room();
    let mut sheets = Vec::new();
    for slide in chosen {
        shop.cancel.check()?;
        let half = Rect::from_min_size(room.min, vec2(room.width(), room.height() * 0.45));
        let rect = fit(SlidePages::size(deck), half);
        let top = rect.bottom() + GAP;
        let own = &deck.slides[*slide].notes;
        let mut parts = Vec::new();
        shop.press.prepare(PAPER.into(), |ui| {
            let heights = (room.bottom() - top, room.height());
            parts = divided(ui, own, room.width(), heights);
        })?;
        let mut parts = parts.into_iter();
        sheets.push(Sheet {
            cells: vec![Cell {
                slide: *slide,
                rect,
                lines: None,
            }],
            notes: parts.next().map(|text| (pos2(room.left(), top), text)),
        });
        sheets.extend(parts.map(|text| Sheet {
            cells: Vec::new(),
            notes: Some((room.min, text)),
        }));
    }
    Ok(sheets)
}

/// Делит текст на части по высоте первого и остальных листов. Строки уже
/// перенесены по ширине.
fn divided(ui: &Ui, text: &str, width: f32, (first, next): (f32, f32)) -> Vec<String> {
    let font = FontId::proportional(TEXT);
    let job = LayoutJob::simple(text.trim_end().to_owned(), font, Color32::BLACK, width);
    let galley = ui.painter().layout_job(job);
    let mut parts: Vec<String> = Vec::new();
    let (mut start, mut height) = (0.0, first);
    for row in &galley.rows {
        let rect = row.rect();
        let line = row.text();
        match parts.last_mut() {
            Some(part) if rect.bottom() - start <= height => {
                part.push('\n');
                part.push_str(&line);
            }
            known => {
                if known.is_some() {
                    (start, height) = (rect.top(), next);
                }
                parts.push(line);
            }
        }
    }
    parts.retain(|part| !part.trim().is_empty());
    parts
}

fn frame(ui: &Ui, cell: &Cell) {
    let painter = ui.painter();
    painter.rect_stroke(cell.rect, 0.0, FRAME, StrokeKind::Outside);
    if let Some(place) = cell.lines {
        let step = place.height() / (LINES + 1) as f32;
        for line in 1..=LINES {
            let y = place.top() + step * line as f32;
            painter.hline(place.x_range(), y, FRAME);
        }
    }
}

/// Название презентации и номер листа.
fn furniture(ui: &Ui, title: &str, number: usize) {
    let font = FontId::proportional(SMALL);
    let mut job = LayoutJob::simple_singleline(title.to_owned(), font.clone(), Color32::DARK_GRAY);
    job.wrap = egui::text::TextWrapping::truncate_at_width(PAPER.x - MARGIN * 2.0);
    let painter = ui.painter();
    let galley = painter.layout_job(job);
    painter.galley(pos2(MARGIN, MARGIN), galley, Color32::DARK_GRAY);
    let corner = (PAPER - Vec2::splat(MARGIN)).to_pos2();
    let number = number.to_string();
    painter.text(
        corner,
        Align2::RIGHT_BOTTOM,
        number,
        font,
        Color32::DARK_GRAY,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slides_fill_sheets_in_order() {
        let chosen: Vec<usize> = (0..7).collect();
        let sheets = grid((960.0, 540.0), &chosen, (2, 3));
        assert_eq!(sheets.len(), 2);
        assert_eq!(sheets[0].cells.len(), 6);
        let [first, second, third] = [0, 1, 2].map(|index| sheets[0].cells[index].rect);
        assert!(second.left() > first.right() && third.top() > first.bottom());
        assert!((first.width() / first.height() - 16.0 / 9.0).abs() < 0.01);
        let own = grid((960.0, 540.0), &chosen, (1, 3));
        assert!(own[0].cells[0].lines.unwrap().left() > own[0].cells[0].rect.right());
    }
}
