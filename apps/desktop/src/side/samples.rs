//! Образцы данных листа или начала раздела. Работа ограничена видимыми карточками.
use super::cards;
use crate::request::Request;
use egui::{Align2, Color32, FontId, Rect, ScrollArea, Sense, Ui, vec2};
use ro_calc::{Cell, CellKey, Range};
use ro_documents::OpenDocument;
use ro_shell::{Jump, OutlineItem, Tab};
use ro_view_kit::{Kit, rgb};

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    tab: &Tab,
    items: &[OutlineItem],
    out: &mut Vec<Request>,
) -> bool {
    let source = match &tab.document {
        OpenDocument::Markdown(own) | OpenDocument::Latex(own) => Some(&own.session),
        OpenDocument::Sheets(_) => None,
        _ => return false,
    };
    let count = items.len();
    let current = items.iter().position(|i| i.is_current);
    let height = cards::height(ui, true);
    ui.spacing_mut().item_spacing.y = 0.;
    let id = ui.scope_id().with("samples");
    let mut list = ScrollArea::vertical().id_salt(id).auto_shrink(false);
    let reveal = ui.data_mut(|d| {
        let old = d.get_temp::<(Option<usize>, f32)>(id);
        d.insert_temp(id, (current, height));
        old != Some((current, height))
    });
    if reveal && let Some(n) = current {
        list = list.vertical_scroll_offset(
            ((n as f32 + 0.5) * height - ui.available_height() / 2.).max(0.),
        );
    }
    list.show_rows(ui, height, count, |ui, rows| {
        for n in rows {
            let item = &items[n];
            let (name, jump) = (item.text.as_str(), item.jump);
            let (response, area) = cards::card(
                ui,
                kit,
                name,
                current == Some(n),
                height,
                vec2(1.65, 1.),
                Sense::click(),
            );
            if response.clicked() {
                out.push(Request::Jump(jump));
            }
            if !ui.is_rect_visible(area) {
                continue;
            }
            if let (Some(s), Jump::Offset(start)) = (source, jump) {
                let text = s.model().text();
                let end = items
                    .get(n + 1)
                    .and_then(|i| match i.jump {
                        Jump::Offset(at) if at > start => Some(at),
                        _ => None,
                    })
                    .unwrap_or(text.len());
                if let Some(body) = text.get(start..end) {
                    excerpt(ui, area, body);
                }
            } else if let OpenDocument::Sheets(own) = &tab.document {
                let key = match jump {
                    Jump::Sheet(sheet) => CellKey::new(sheet, Cell::default()),
                    Jump::Cell(key) => key,
                    _ => continue,
                };
                grid(ui, kit, area, own.session.model(), key);
            }
        }
    });
    true
}

fn excerpt(ui: &Ui, area: Rect, text: &str) {
    let rect = area.shrink(5.);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mut at = rect.min;
    let size = (area.width() / 21.).clamp(6., 12.);
    let snippet: String = text.chars().take(1200).collect();
    for line in snippet.lines().take(12) {
        let heading = line.trim_start().starts_with('#');
        let font = FontId::proportional(if heading { size * 1.25 } else { size });
        let color = if heading {
            Color32::BLACK
        } else {
            Color32::from_gray(60)
        };
        let line = line.trim_start_matches('#').trim();
        let galley = p.layout(line.to_owned(), font, color, rect.width());
        let h = galley.size().y;
        p.galley(at, galley, color);
        at.y += h + 1.;
        if at.y >= rect.bottom() {
            break;
        }
    }
}

fn grid(ui: &Ui, kit: &Kit, area: Rect, book: &ro_sheets::Workbook, start: CellKey) {
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let size = vec2(area.width() / 4., area.height() / 8.);
    let font = FontId::proportional((size.y * 0.68).min(13.));
    for row in 0..8 {
        for col in 0..4 {
            let cell = Cell::new(start.cell.row + row, start.cell.column + col);
            let key = CellKey::new(start.sheet, cell);
            let rect = Rect::from_min_size(
                area.min + vec2(size.x * col as f32, size.y * row as f32),
                size,
            );
            if book.range_is_visible(key.sheet, Range::cell(cell)) {
                let format = book.styled_format(key);
                if let Some(fill) = format.fill {
                    p.rect_filled(rect, 0., rgb(fill));
                }
                let shown = book.shown_as(key, &format, kit.language);
                let text: String = shown.text.chars().take(24).collect();
                let color = shown.color.map_or(Color32::BLACK, rgb);
                let mut job = egui::text::LayoutJob::simple_singleline(text, font.clone(), color);
                job.wrap = egui::text::TextWrapping::truncate_at_width(size.x - 5.);
                let galley = p.layout_job(job);
                let align = if shown.is_number {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::LEFT_CENTER
                };
                let at = align.align_size_within_rect(galley.size(), rect.shrink(2.));
                p.with_clip_rect(rect.shrink(1.).intersect(p.clip_rect()))
                    .galley(at.min, galley, color);
            }
            p.rect_stroke(
                rect,
                0.,
                (0.5, Color32::from_gray(210)),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// У исходника без заголовков переходы ведут к группам строк.
/// Индекс строится вместе со структурой, а не при каждой прокрутке.
pub(super) fn sections(doc: &OpenDocument, lang: ro_i18n::Language) -> Vec<OutlineItem> {
    let (OpenDocument::Markdown(own) | OpenDocument::Latex(own)) = doc else {
        return Vec::new();
    };
    let source = own.session.model();
    let step = source.text_counts().0.div_ceil(10_000).max(12);
    let starts = std::iter::once(0).chain(source.text().match_indices('\n').map(|(i, _)| i + 1));
    let mut items: Vec<_> = starts
        .step_by(step)
        .enumerate()
        .map(|(n, offset)| {
            let number = n * step + 1;
            OutlineItem {
                level: 0,
                text: ro_i18n::tr!(lang, "Строка {number}", "Line {number}"),
                jump: Jump::Offset(offset),
                is_current: false,
                is_hidden: false,
            }
        })
        .collect();
    let head = own.session.selection().head;
    if let Some(item) = items
        .iter_mut()
        .rev()
        .find(|i| matches!(i.jump,Jump::Offset(at) if at<=head))
    {
        item.is_current = true;
    }
    items
}
