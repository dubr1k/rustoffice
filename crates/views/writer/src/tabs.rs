//! Табуляция. Знак занимает в строке ровно столько места, чтобы текст после
//! него встал на позицию. Позиции ищутся заново в каждой строке, поэтому после
//! переноса набор начинается сначала.

use egui::text::{LayoutJob, TextFormat as Glyphs};
use egui::{Align, Color32, Context, FontFamily, FontId, Painter, Rect, Stroke, pos2, vec2};
use ro_view_kit::caret;
use ro_writer::{ParagraphFormat, TabKind, TabLeader, TabStop};

use crate::shape::twips;

/// Полдюйма: шаг Word, если документ не задал свой.
const STEP: i32 = 720;
/// Абзац с большим числом знаков показывается с обычной табуляцией, чтобы
/// вёрстка не росла квадратично.
const MAX_MARKS: usize = 256;
/// Больше знаков заполнителя в одной строке не бывает.
const MAX_FILL: usize = 2000;

/// Часть абзаца до вёрстки.
pub(crate) enum Part<'a> {
    Text(&'a str, Glyphs),
    Tab(Glyphs),
}

/// Место знака табуляции, которое видно на странице.
#[derive(Clone)]
pub(crate) struct Fill {
    /// Номер символа в абзаце.
    pub symbol: usize,
    pub leader: TabLeader,
    pub glyphs: Glyphs,
}

/// Поле, в котором стоят позиции, в точках экрана от начала строк абзаца.
pub(crate) struct Tabs<'a> {
    ctx: &'a Context,
    stops: Vec<(f32, TabStop)>,
    step: f32,
    /// Начало строк абзаца от левого края колонки.
    left: f32,
    width: f32,
    first: f32,
    /// Отступ строк после первой.
    rest: f32,
    marks: usize,
}

impl<'a> Tabs<'a> {
    pub fn new(
        ctx: &'a Context,
        format: &ParagraphFormat,
        is_list: bool,
        step: Option<i32>,
        width: f32,
        scale: f32,
    ) -> Self {
        let first = match is_list {
            true => 0,
            false => format.indent_first.unwrap_or(0),
        };
        let start = format.indent_start.unwrap_or(0);
        let left = twips(start.saturating_add(first.min(0)), scale);
        let mut stops: Vec<TabStop> = format
            .stops()
            .filter(|stop| stop.kind != TabKind::Bar)
            .collect();
        // Выступ сам служит позицией: так выравнивают пункты, набранные руками.
        if first < 0 && stops.iter().all(|stop| stop.at != start) {
            stops.push(TabStop::left(start));
            stops.sort_unstable_by_key(|stop| stop.at);
        }
        Self {
            ctx,
            stops: stops
                .into_iter()
                .map(|stop| (twips(stop.at, scale) - left, stop))
                .collect(),
            step: twips(step.unwrap_or(STEP), scale).max(1.0),
            left,
            width,
            first: twips(first.max(0), scale),
            rest: twips(first.min(0), scale).abs(),
            marks: 0,
        }
    }

    /// Оформление знака, перед которым уже набран `before`.
    pub fn place(
        &mut self,
        before: &LayoutJob,
        following: &[Part<'_>],
        glyphs: &Glyphs,
    ) -> (Glyphs, TabLeader) {
        self.marks += 1;
        if self.marks > MAX_MARKS {
            return (glyphs.clone(), TabLeader::None);
        }
        let pixel = 1.0 / self.ctx.pixels_per_point();
        let mut x = self.end_of(before);
        if x + pixel >= self.width {
            // Знак не помещается и уходит на следующую строку.
            x = self.rest;
        }
        let (target, stop) = self.next(x);
        let (whole, anchor) = match stop.kind {
            TabKind::Left => (0.0, 0.0),
            kind => self.measure(following, kind),
        };
        let mut space = target - anchor - x;
        // Текст у правого поля не должен перейти на другую строку из-за
        // округления, а позиция за полем останавливается на нём.
        space = space.min(self.width - whole - x - pixel).max(pixel);
        (self.spacer(space, glyphs), stop.leader)
    }

    /// Где закончилась последняя строка набранного текста.
    fn end_of(&self, before: &LayoutJob) -> f32 {
        let is_fresh = before.text.is_empty();
        if is_fresh || before.text.ends_with('\n') {
            return if is_fresh { self.first } else { self.rest };
        }
        let mut probe = before.clone();
        (probe.halign, probe.justify) = (Align::Min, false);
        if let Some(section) = probe.sections.first_mut() {
            section.leading_space = self.first;
        }
        for section in &mut probe.sections {
            section.wrap_indent = self.rest;
        }
        let galley = self.ctx.fonts_mut(|fonts| fonts.layout_job(probe));
        galley
            .rows
            .last()
            .and_then(|row| Some(row.pos.x + row.glyphs.last()?.max_x()))
            .unwrap_or(0.0)
    }

    fn next(&self, x: f32) -> (f32, TabStop) {
        let found = self.stops.iter().find(|(at, _)| *at > x + 0.5);
        found.copied().unwrap_or_else(|| {
            let passed = ((x + 0.5 + self.left) / self.step).floor();
            let at = (passed + 1.0) * self.step - self.left;
            (at, TabStop::default())
        })
    }

    /// Ширина текста до следующей табуляции и точка, которая встаёт на позицию.
    fn measure(&self, following: &[Part<'_>], kind: TabKind) -> (f32, f32) {
        let mut job = LayoutJob {
            keep_trailing_whitespace: true,
            round_output_to_gui: false,
            ..LayoutJob::default()
        };
        for part in following {
            let Part::Text(text, glyphs) = part else {
                break;
            };
            let line = text.split('\n').next().unwrap_or_default();
            job.append(line, 0.0, glyphs.clone());
            if line.len() < text.len() {
                break;
            }
        }
        if job.text.is_empty() {
            return (0.0, 0.0);
        }
        let point = decimal_point(&job.text);
        let galley = self.ctx.fonts_mut(|fonts| fonts.layout_job(job));
        let whole = galley.size().x;
        let anchor = match kind {
            TabKind::Center => whole / 2.0,
            TabKind::Decimal => caret::caret(&galley, point).left(),
            _ => whole,
        };
        (whole, anchor)
    }

    /// Знак табуляции заданной ширины. Строка может перейти сразу после него.
    fn spacer(&self, width: f32, glyphs: &Glyphs) -> Glyphs {
        let sample = FontId::new(100.0, FontFamily::Proportional);
        let (own, height) = self.ctx.fonts_mut(|fonts| {
            (
                fonts.glyph_width(&sample, '\t'),
                fonts.row_height(&glyphs.font_id),
            )
        });
        let font_id = FontId::new(sample.size * width / own.max(1.0), sample.family);
        Glyphs {
            line_height: Some(glyphs.line_height.unwrap_or(height)),
            valign: glyphs.valign,
            ..Glyphs::simple(font_id, Color32::TRANSPARENT)
        }
    }
}

/// Номер символа, который встаёт на позицию: разделитель первого числа, конец
/// числа без разделителя или конец текста.
fn decimal_point(text: &str) -> usize {
    let symbols: Vec<char> = text.chars().collect();
    let is_digit = |index: usize| symbols.get(index).is_some_and(char::is_ascii_digit);
    let Some(first) = (0..symbols.len()).find(|index| is_digit(*index)) else {
        return symbols.len();
    };
    let is_point = |index: usize| matches!(symbols[index], '.' | ',');
    let mut point = first.checked_sub(1).filter(|index| is_point(*index));
    let mut end = first;
    while end < symbols.len() {
        let is_inside = match symbols[end] {
            symbol if symbol.is_ascii_digit() => true,
            '.' | ',' if is_digit(end + 1) => {
                point = Some(end);
                true
            }
            ' ' | '\u{A0}' | '\u{202F}' | '\'' => is_digit(end + 1),
            _ => false,
        };
        if !is_inside {
            break;
        }
        end += 1;
    }
    point.unwrap_or(end)
}

/// Рисует заполнитель в месте знака. Точки соседних строк стоят друг под
/// другом: они отсчитываются от края страницы `edge`.
pub(crate) fn paint(painter: &Painter, fill: &Fill, place: Rect, valign: Align, edge: f32) {
    let symbol = match fill.leader {
        TabLeader::Dots => Some('.'),
        TabLeader::Hyphens => Some('-'),
        TabLeader::MiddleDots => Some('·'),
        TabLeader::None | TabLeader::Line | TabLeader::Heavy => None,
    };
    let plain = Glyphs {
        underline: Stroke::NONE,
        strikethrough: Stroke::NONE,
        ..fill.glyphs.clone()
    };
    let color = plain.color;
    let step = symbol.map_or(0.0, |symbol| {
        painter.fonts_mut(|fonts| fonts.glyph_width(&plain.font_id, symbol))
    });
    let mut left = place.left();
    let mut text = " ".to_owned();
    if let Some(symbol) = symbol
        && step > 0.1
    {
        left = edge + ((place.left() - edge) / step).ceil() * step;
        let count = ((place.right() - left) / step).floor().max(0.0) as usize;
        text = symbol.to_string().repeat(count.min(MAX_FILL));
    }
    let galley = painter.layout_job(LayoutJob::single_section(text, plain));
    let slack = place.height() - galley.size().y;
    let top = place.top() + slack * valign.to_factor();
    let glyph = galley.rows.first().and_then(|row| row.glyphs.first());
    let base = glyph.map_or(place.bottom(), |glyph| top + glyph.font_rect().bottom());
    let thin = (fill.glyphs.font_id.size / 14.0).max(1.0);
    let leader = match fill.leader {
        TabLeader::Line => Stroke::new(thin, color),
        TabLeader::Heavy => Stroke::new(thin * 2.0, color),
        _ => fill.glyphs.underline,
    };
    painter.hline(place.x_range(), base, leader);
    painter.galley(pos2(left, top), galley, color);
}

/// Вертикальные черты абзаца на высоту его строк.
pub(crate) fn paint_bars(painter: &Painter, format: &ParagraphFormat, strip: Rect, scale: f32) {
    for stop in format.stops().filter(|stop| stop.kind == TabKind::Bar) {
        let x = strip.left() + twips(stop.at, scale);
        let stroke = Stroke::new((0.75 * scale).max(1.0), Color32::BLACK);
        painter.line_segment([pos2(x, strip.top()), pos2(x, strip.bottom())], stroke);
    }
}

/// Маркер вида позиции на линейке: ножка и полка, у разделителя ещё точка.
pub(crate) fn marker(painter: &Painter, at: egui::Pos2, kind: TabKind, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let (top, bottom) = (at.y - 4.0, at.y + 3.0);
    painter.line_segment([pos2(at.x, top), pos2(at.x, bottom)], stroke);
    let shelf = match kind {
        TabKind::Left => (0.0, 5.0),
        TabKind::Right => (-5.0, 0.0),
        TabKind::Center | TabKind::Decimal => (-4.0, 4.0),
        TabKind::Bar | TabKind::Clear => return,
    };
    let ends = [pos2(at.x + shelf.0, bottom), pos2(at.x + shelf.1, bottom)];
    painter.line_segment(ends, stroke);
    if kind == TabKind::Decimal {
        painter.circle_filled(at + vec2(3.0, -1.0), 1.0, color);
    }
}
