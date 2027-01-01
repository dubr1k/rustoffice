//! Абзац, который переходит в колонку другой ширины. Каждая часть верстается
//! своим заданием, а строки складываются в одну вёрстку, чтобы каретка,
//! выделение и щелчок не знали о частях.

use std::ops::Range;
use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Align, Context, Galley, epaint::text::PlacedRow};

use crate::wrapping::{enclose, shape, slice};

/// Символы абзаца в одной колонке.
#[derive(Clone)]
pub(crate) struct Cut {
    pub symbols: Range<usize>,
    /// Задание всего абзаца под ширину колонки.
    pub job: Arc<LayoutJob>,
    /// Начало строк относительно первой колонки.
    pub start: f32,
}

/// Строки части абзаца. Перенос в конце части не даёт пустой строки.
pub(crate) fn rows(ctx: &Context, job: &LayoutJob, symbols: &Range<usize>) -> Vec<PlacedRow> {
    let text = &job.text;
    let is_end = ro_text::byte_at(text, symbols.end) == text.len();
    // Текст берётся до конца абзаца: последняя строка части не последняя в
    // абзаце и при выключке растягивается, как остальные.
    let start = ro_text::byte_at(text, symbols.start);
    let galley = shape(ctx, slice(job, start..text.len()));
    let mut left = symbols.len();
    let mut output = Vec::with_capacity(galley.rows.len());
    for row in &galley.rows {
        if left == 0 && !is_end {
            break;
        }
        left = left.saturating_sub(count(row));
        output.push(row.clone());
    }
    output
}

pub(crate) fn count(row: &PlacedRow) -> usize {
    row.char_count_including_newline().0
}

/// Складывает части. `job` — задание под первую колонку.
pub(crate) fn compose(ctx: &Context, job: &Arc<LayoutJob>, cuts: &[Cut]) -> Arc<Galley> {
    let mut galley = shape(ctx, (**job).clone());
    let own = Arc::make_mut(&mut galley);
    own.rows.clear();
    let mut top = 0.0;
    for cut in cuts {
        let wider = cut.job.wrap.max_width - job.wrap.max_width;
        // Точка отсчёта строк у вёрстки общая, а край колонки свой.
        let shift = cut.start
            + match job.halign {
                Align::Min => 0.0,
                Align::Center => wider * 0.5,
                Align::Max => wider,
            };
        let mut bottom = top;
        for mut row in rows(ctx, &cut.job, &cut.symbols) {
            row.pos.x += shift;
            row.pos.y += top;
            bottom = row.rect().bottom();
            own.rows.push(row);
        }
        top = bottom;
    }
    enclose(own, (**job).clone());
    galley
}

/// Координаты и глифы уже готовы. В PDF оформление выбирается по позиции
/// в исходной строке, поэтому текст и секции обрезаются вместе с рядами.
pub(crate) fn printed_rows(mut galley: Arc<Galley>, rows: Range<usize>) -> Arc<Galley> {
    let Some(lines) = galley.rows.get(rows.clone()) else {
        return galley;
    };
    let skip = galley.rows[..rows.start].iter().map(count).sum::<usize>();
    let take = lines.iter().map(count).sum::<usize>();
    let text = &galley.job.text;
    let first = ro_text::byte_at(text, skip);
    let end = first + ro_text::byte_at(&text[first..], take);
    let job = slice(&galley.job, first..end);
    let own = Arc::make_mut(&mut galley);
    own.rows.truncate(rows.end);
    own.rows.drain(..rows.start);
    enclose(own, job);
    galley
}
