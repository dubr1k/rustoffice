//! Визуальная правка: исходник с настоящим оформлением и спрятанными знаками
//! разметки. Каретка и правки остаются в координатах файла, поэтому записи,
//! которых не касались, не меняются.

pub(crate) mod marks;
mod piece;
mod plan;

use std::ops::Range;
use std::sync::Arc;

use egui::{FontId, Stroke, TextFormat, Ui};
use ro_i18n::Language;
use ro_markdown::{InlineStyle, preview};
use ro_view_kit::Kit;

use crate::editor::Metrics;
use crate::preview::Parsed;
use crate::row::{Backdrop, Builder, Label, Row};
use crate::tree::{heading_scale, text_format};
pub(crate) use plan::Piece;
use plan::{LeafKind, Plan, Span};

/// Насколько текст ушёл от того, который разобран. Большой документ
/// разбирается в другом потоке и отстаёт от набора.
#[derive(Debug, Clone, Copy, Default)]
struct Shift {
    /// Совпадающие байты в начале.
    head: usize,
    /// Начало совпадающего конца в разобранном тексте и сейчас.
    old_tail: usize,
    new_tail: usize,
}

impl Shift {
    fn between(old: &str, new: &str) -> Self {
        if old == new {
            let end = old.len() + 1;
            return Self {
                head: end,
                old_tail: end,
                new_tail: end,
            };
        }
        let same = |(a, b): &(u8, u8)| a == b;
        let head = old.bytes().zip(new.bytes()).take_while(same).count();
        let rest = old.len().min(new.len()) - head;
        let pairs = old.bytes().rev().zip(new.bytes().rev());
        let tail = pairs.take(rest).take_while(same).count();
        Self {
            head,
            old_tail: old.len() - tail,
            new_tail: new.len() - tail,
        }
    }

    /// Строка в разобранном тексте, если её не меняли.
    fn to_old(self, line: &Range<usize>) -> Option<Range<usize>> {
        if line.end < self.head {
            return Some(line.clone());
        }
        // Перевод строки перед строкой тоже должен совпадать.
        let is_after = line.start > self.new_tail;
        is_after.then(|| {
            let back = |at: usize| at - self.new_tail + self.old_tail;
            back(line.start)..back(line.end)
        })
    }

    /// Строки разобранного текста в нынешнем.
    fn to_new(self, lines: &Range<usize>) -> Option<Range<usize>> {
        let swapped = Self {
            head: self.head,
            old_tail: self.new_tail,
            new_tail: self.old_tail,
        };
        swapped.to_old(lines)
    }
}

#[derive(Default)]
pub(crate) struct Visual {
    plan: Plan,
    /// Текст, из которого построен план.
    text: String,
    /// Номер разбора и язык подписей.
    seen: Option<(u64, Language)>,
    shift: Shift,
}

impl Visual {
    pub fn update(&mut self, parsed: &Parsed, text: &str, language: Language) {
        let seen = Some((parsed.count, language));
        if self.seen != seen {
            self.seen = seen;
            self.text.clone_from(&parsed.text);
            self.plan = Plan::new(&self.text, &parsed.blocks, language);
        }
        self.track(text);
    }

    /// Учитывает правку, которую ещё не разобрали.
    pub fn track(&mut self, text: &str) {
        self.shift = Shift::between(&self.text, text);
    }

    /// Блок, который рисуется целиком, и его строки в исходнике.
    pub fn piece(&self, line: &Range<usize>) -> Option<(Arc<Piece>, Range<usize>)> {
        let piece = self.plan.piece_at(self.shift.to_old(line)?.start)?;
        Some((Arc::clone(piece), self.shift.to_new(&piece.lines)?))
    }

    /// Адрес ссылки в этом месте.
    pub fn target(&self, line: &Range<usize>, offset: usize) -> Option<String> {
        let old = self.shift.to_old(line)?;
        let at = old.start + offset.checked_sub(line.start)?;
        let mut spans = self.plan.spans_in(&old);
        let found = spans.find(|span| span.range.contains(&at) && span.target.is_some())?;
        found.target.clone()
    }

    /// Вёрстка строки. `is_open` — показать знаки разметки.
    pub fn row(
        &self,
        ui: &Ui,
        kit: &mut Kit,
        text: &str,
        line: &Range<usize>,
        metrics: Metrics,
        is_open: bool,
    ) -> Row {
        let content = &text[line.clone()];
        let own;
        let (plan, old) = match self.shift.to_old(line) {
            Some(old) => (&self.plan, old),
            None => {
                // Строку только что правили: до общего разбора хватит её самой.
                own = Plan::new(content, &preview(content), kit.language);
                (&own, 0..content.len())
            }
        };
        let mut painter = Painter {
            ui,
            kit,
            content,
            old: old.clone(),
            metrics,
            is_open,
        };
        let mut row = painter.row(plan);
        if is_open {
            return row;
        }
        row.labels = labels(plan, &old, line.start, metrics.zoom);
        row
    }

    /// Знаки пунктов перед блоком, который рисуется целиком.
    pub fn labels(&self, line: &Range<usize>, zoom: f32) -> Vec<(f32, Label)> {
        let old = self.shift.to_old(line);
        old.map_or_else(Vec::new, |old| labels(&self.plan, &old, line.start, zoom))
    }
}

/// Знаки пунктов строки `old`, которая сейчас начинается в `start`.
fn labels(plan: &Plan, old: &Range<usize>, start: usize, zoom: f32) -> Vec<(f32, Label)> {
    plan.items_in(old)
        .map(|item| {
            let label = match &item.label {
                // Отметка нужна в координатах нынешнего текста.
                Label::Task(done, marker) if marker.start >= old.start => {
                    let start = start + (marker.start - old.start);
                    Label::Task(*done, start..start + marker.len())
                }
                Label::Task(..) => Label::Bullet,
                label => label.clone(),
            };
            (item.inset * zoom - 6.0, label)
        })
        .collect()
}

struct Painter<'a> {
    ui: &'a Ui,
    kit: &'a mut Kit,
    content: &'a str,
    /// Строка в разобранном тексте.
    old: Range<usize>,
    metrics: Metrics,
    is_open: bool,
}

impl Painter<'_> {
    fn plain(&self, color: egui::Color32) -> TextFormat {
        TextFormat::simple(FontId::proportional(self.metrics.font), color)
    }

    fn row(&mut self, plan: &Plan) -> Row {
        let colors = self.kit.colors;
        let whole = 0..self.content.len();
        let (width, zoom) = (self.metrics.width, self.metrics.zoom);
        let mono = |color| {
            let font = FontId::monospace(self.metrics.font * 0.92);
            TextFormat::simple(font, color)
        };
        // Открытая таблица видна моноширинной: так совпадают её столбцы.
        let is_piece = plan.piece_at(self.old.start).is_some();
        let Some(leaf) = plan.leaf_at(self.old.start).filter(|_| !is_piece) else {
            let mut builder = Builder::default();
            let item = plan.items_in(&self.old).last();
            let format = if is_piece {
                mono(colors.text)
            } else {
                self.plain(colors.weak)
            };
            // Пустой пункт: видна только его метка.
            let body = self.content.trim_start();
            let mark = crate::lists::marker(body).map_or(0, str::len);
            let is_empty = item.is_some() && body[mark..].trim().is_empty();
            if self.is_open || !is_empty {
                builder.source(self.content, whole, format.clone());
            }
            let x = item
                .filter(|_| is_empty && !self.is_open)
                .map_or(0.0, |item| item.inset * zoom);
            return builder.finish(self.ui, x, width - x, format);
        };
        let bars = leaf.bars.iter().map(|bar| bar * zoom).collect();
        let mut row = match leaf.kind {
            LeafKind::Text(level) => {
                let size = self.metrics.font * heading_scale(level);
                self.text(plan, leaf.inset * zoom, size, level > 0)
            }
            LeafKind::Term => self.text(plan, leaf.inset * zoom, self.metrics.font, true),
            LeafKind::Rule if !self.is_open => {
                let format = self.plain(colors.weak);
                let mut row = Builder::default().finish(self.ui, 0.0, width, format);
                row.backdrop = Backdrop::Rule;
                row
            }
            LeafKind::Code | LeafKind::Raw | LeafKind::Rule => {
                let is_edge = leaf.kind != LeafKind::Code
                    || self.content.trim_start().starts_with(['`', '~']);
                let format = mono(if is_edge { colors.weak } else { colors.text });
                let mut builder = Builder::default();
                builder.source(self.content, whole, format.clone());
                let pad = 8.0 * zoom;
                let mut row = builder.finish(self.ui, pad, width - 2.0 * pad, format);
                if leaf.kind != LeafKind::Rule {
                    row.backdrop = Backdrop::Code;
                }
                row
            }
        };
        row.bars = bars;
        row
    }

    /// Текст абзаца или заголовка. Знаки разметки видны только в открытой
    /// строке.
    fn text(&mut self, plan: &Plan, inset: f32, size: f32, bold: bool) -> Row {
        let weak = TextFormat::simple(FontId::proportional(size), self.kit.colors.weak);
        let mut builder = Builder::default();
        let mut at = 0;
        let mut prefix = None;
        let old = self.old.clone();
        for span in plan.spans_in(&old) {
            let start = span.range.start.max(self.old.start) - self.old.start;
            let end = span.range.end.min(self.old.end) - self.old.start;
            // Разбор мог отстать: участки не должны накладываться.
            let start = start.max(at);
            if start >= end || self.content.get(start..end).is_none() {
                continue;
            }
            prefix.get_or_insert(start);
            if self.is_open {
                builder.source(self.content, at..start, weak.clone());
            }
            self.span(&mut builder, span, start..end, size, bold);
            at = end;
        }
        if self.is_open {
            builder.source(self.content, at..self.content.len(), weak.clone());
        }
        // Открытый знак пункта занимает место отступа, и текст почти не
        // сдвигается.
        let x = match prefix.filter(|_| self.is_open) {
            Some(prefix) => {
                let marks = self.content[..prefix].to_owned();
                let font = weak.font_id.clone();
                let color = self.kit.colors.weak;
                let marks = self.ui.painter().layout_no_wrap(marks, font, color);
                (inset - marks.size().x).max(0.0)
            }
            None if self.is_open => 0.0,
            None => inset,
        };
        builder.finish(self.ui, x, self.metrics.width - x, weak)
    }

    fn span(
        &mut self,
        builder: &mut Builder,
        span: &Span,
        range: Range<usize>,
        size: f32,
        bold: bool,
    ) {
        let ctx = self.ui.ctx();
        let mut format = text_format(self.kit, ctx, span.style, size, bold);
        if span.target.is_some() {
            format.color = self.kit.colors.accent;
            format.underline = Stroke::new(1.0, self.kit.colors.accent);
        }
        // Запись на нескольких строках не рисуется: она повторилась бы в каждой.
        let is_whole = self.old.start <= span.range.start && span.range.end <= self.old.end;
        if self.is_open || !is_whole {
            return builder.source(self.content, range, format);
        }
        if let Some(equation) = &span.equation {
            let text = text_format(self.kit, ctx, InlineStyle::default(), size, bold);
            let (fonts, width) = (&mut self.kit.fonts, self.metrics.width);
            let is_display = span.style.display;
            let drawing = ro_equations_view::fit(ctx, fonts, equation, &text, is_display, width);
            return builder.formula(self.ui, drawing, range, text);
        }
        match &span.stand_in {
            Some(text) => builder.stand_in(text, range, format),
            None => builder.source(self.content, range, format),
        }
    }
}
