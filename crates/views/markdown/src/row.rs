//! Строка документа на экране. Показанные символы не всегда совпадают с
//! исходником: знаки разметки можно спрятать, а формулу нарисовать.

use std::ops::Range;
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Galley, Pos2, Rect, Ui};
use ro_equations_view::Drawing;
use ro_view_kit::{GAP, caret};

/// Участок строки, у которого известно место в исходнике.
struct Segment {
    symbols: Range<usize>,
    /// Байты от начала строки.
    source: Range<usize>,
    /// Показан ли исходник символ в символ.
    is_exact: bool,
}

struct Formula {
    symbol: usize,
    drawing: Drawing,
    format: TextFormat,
}

/// Знак слева от пункта списка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Label {
    Bullet,
    Text(String),
    /// Отметка задачи и её диапазон в исходнике.
    Task(bool, Range<usize>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Backdrop {
    #[default]
    None,
    Code,
    /// Горизонтальная черта вместо текста.
    Rule,
}

pub(crate) struct Row {
    pub galley: Arc<Galley>,
    /// Отступ текста от левого края.
    pub x: f32,
    segments: Vec<Segment>,
    formulas: Vec<Formula>,
    /// Знаки и правый край каждого.
    pub labels: Vec<(f32, Label)>,
    /// Черты цитат.
    pub bars: Vec<f32>,
    pub backdrop: Backdrop,
}

impl Row {
    /// Байт строки перед символом вёрстки.
    pub fn byte(&self, content: &str, symbol: usize) -> usize {
        for segment in &self.segments {
            if symbol > segment.symbols.end {
                continue;
            }
            let inside = symbol.saturating_sub(segment.symbols.start);
            return match segment.is_exact {
                true => {
                    let own = &content[segment.source.clone()];
                    segment.source.start + ro_text::byte_at(own, inside)
                }
                false if inside == 0 => segment.source.start,
                false => segment.source.end,
            };
        }
        content.len()
    }

    /// Символ вёрстки, перед которым стоит байт строки. Спрятанное место
    /// относится к следующему видимому.
    pub fn symbol(&self, content: &str, byte: usize) -> usize {
        for segment in &self.segments {
            if byte < segment.source.start {
                return segment.symbols.start;
            }
            if byte > segment.source.end {
                continue;
            }
            return match segment.is_exact {
                true => {
                    let own = &content[segment.source.clone()];
                    segment.symbols.start + ro_text::char_at(own, byte - segment.source.start)
                }
                false if byte < segment.source.end => segment.symbols.start,
                false => segment.symbols.end,
            };
        }
        self.segments.last().map_or(0, |last| last.symbols.end)
    }

    /// Рисует текст и формулы.
    pub fn paint(&self, ui: &Ui, at: Pos2, color: egui::Color32) {
        ui.painter().galley(at, Arc::clone(&self.galley), color);
        for formula in &self.formulas {
            if let Some((_, rect)) = caret::symbol(&self.galley, formula.symbol) {
                let rect = rect.translate(at.to_vec2());
                let origin = ro_equations_view::origin(ui.ctx(), rect, &formula.format);
                formula.drawing.paint(ui.painter(), origin);
            }
        }
    }
}

/// Собирает строку из участков по порядку.
#[derive(Default)]
pub(crate) struct Builder {
    job: LayoutJob,
    count: usize,
    segments: Vec<Segment>,
    formulas: Vec<Formula>,
}

impl Builder {
    fn segment(&mut self, count: usize, source: Range<usize>, is_exact: bool) {
        self.segments.push(Segment {
            symbols: self.count..self.count + count,
            source,
            is_exact,
        });
        self.count += count;
    }

    /// Исходник как есть.
    pub fn source(&mut self, content: &str, range: Range<usize>, format: TextFormat) {
        let text = &content[range.clone()];
        if text.is_empty() {
            return;
        }
        self.segment(text.chars().count(), range, true);
        self.job.append(text, 0.0, format);
    }

    /// Другой текст вместо исходника.
    pub fn stand_in(&mut self, text: &str, range: Range<usize>, format: TextFormat) {
        self.segment(text.chars().count(), range, false);
        self.job.append(text, 0.0, format);
    }

    pub fn formula(&mut self, ui: &Ui, drawing: Drawing, range: Range<usize>, format: TextFormat) {
        let room = ro_equations_view::room(ui.ctx(), &drawing, &format);
        self.formulas.push(Formula {
            symbol: self.count,
            drawing,
            format,
        });
        self.segment(GAP.chars().count(), range, false);
        self.job.append(GAP, 0.0, room);
    }

    /// `empty` задаёт высоту строки без видимого текста.
    pub fn finish(mut self, ui: &Ui, x: f32, width: f32, empty: TextFormat) -> Row {
        if self.job.sections.is_empty() {
            self.job.append("", 0.0, empty);
        }
        self.job.wrap = TextWrapping {
            max_width: width,
            ..TextWrapping::default()
        };
        self.job.keep_trailing_whitespace = true;
        Row {
            galley: ui.fonts_mut(|fonts| fonts.layout_job(self.job)),
            x,
            segments: self.segments,
            formulas: self.formulas,
            labels: Vec::new(),
            bars: Vec::new(),
            backdrop: Backdrop::None,
        }
    }
}

/// Область знака пункта: по ней видно, что щёлкнули по отметке задачи.
pub(crate) fn label_area(right: f32, height: f32, side: f32) -> Rect {
    let center = egui::pos2(right - side * 0.5, height / 2.0);
    Rect::from_center_size(center, egui::Vec2::splat(side))
}
