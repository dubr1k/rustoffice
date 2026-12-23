//! Вёрстка текста внутри фигуры или ячейки. Число символов в вёрстке и в абзаце
//! одинаково.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, Context, FontId, Galley, Rect, Stroke, Vec2, vec2};
use ro_slides::shapes::{Color, Slot, Theme};
use ro_slides::{
    Align as TextAlign, Anchor, Bullet, Caps, Caret, Cell, Count, EMU_PER_POINT, LINE_BREAK,
    LevelStyle, MarkerSize, Shape, Spacing, TextParagraph, TextRun, TextStyle,
};
use ro_view_kit::{Fonts, caret, rgb};

use crate::symbols;
use crate::tabs::Field;

/// Кегль DrawingML, если его не задал ни один источник.
const DEFAULT_CENTIPOINTS: u32 = 1800;
/// Уже этого текст в фигуре не переносится.
const FREE: f32 = 100_000.0;

pub(crate) struct Line {
    pub galley: Arc<Galley>,
    /// Точка, от которой egui отсчитывает строки: край или середина.
    pub corner: Vec2,
    /// Маркер или номер и его место.
    pub label: Option<(Arc<Galley>, Vec2)>,
}

/// Абзацы. Координаты отсчитываются от левого верхнего угла области.
pub(crate) struct Body {
    pub lines: Vec<Line>,
    /// Высота текста вместе с полями.
    pub height: f32,
}

/// Что верстать: текст и его окружение.
pub(crate) struct Text<'a> {
    pub paragraphs: &'a [TextParagraph],
    pub levels: &'a [LevelStyle],
    /// Стиль, который лежит между уровнем и участком: ячейка таблицы.
    pub base: Option<&'a TextStyle>,
    /// Поля в EMU: слева, сверху, справа, снизу.
    pub insets: [i64; 4],
    pub anchor: Anchor,
    pub shrink: (u32, u32),
    pub wraps: bool,
}

impl<'a> Text<'a> {
    pub fn of(shape: &'a Shape) -> Option<Self> {
        Some(Self {
            paragraphs: shape.text.as_deref()?,
            levels: &shape.levels,
            base: None,
            insets: shape.insets,
            anchor: shape.anchor,
            shrink: shape.shrink,
            wraps: shape.wraps,
        })
    }

    pub fn cell(cell: &'a Cell, levels: &'a [LevelStyle], base: &'a TextStyle) -> Self {
        Self {
            paragraphs: &cell.text,
            levels,
            base: Some(base),
            insets: cell.insets,
            anchor: cell.anchor,
            shrink: (0, 0),
            wraps: true,
        }
    }
}

pub(crate) struct Shaper<'a> {
    pub ctx: &'a Context,
    pub fonts: &'a mut Fonts,
    pub theme: &'a Theme,
    /// Точек экрана в пункте слайда.
    pub scale: f32,
    /// Номер слайда для полей макета.
    pub number: usize,
}

impl Shaper<'_> {
    fn emu(&self, value: i64) -> f32 {
        (value as f64 / EMU_PER_POINT as f64) as f32 * self.scale
    }

    /// Текст в области размером `size` точек экрана.
    pub fn body(&mut self, text: &Text<'_>, size: Vec2) -> Body {
        let [left, top, right, bottom] = text.insets.map(|inset| self.emu(inset));
        let width = (size.x - left - right).max(1.0);
        let labels = labels(text.paragraphs, text.levels);
        let empty = LevelStyle::default();
        let mut lines = Vec::with_capacity(text.paragraphs.len());
        let mut y = 0.0;
        for (index, paragraph) in text.paragraphs.iter().enumerate() {
            let known = text.levels.get(usize::from(paragraph.level));
            let mut level = known.unwrap_or(&empty).clone();
            if let Some(base) = text.base {
                level.style = base.over(&level.style);
            }
            level.margin = paragraph.margin.unwrap_or(level.margin);
            level.indent = paragraph.indent.unwrap_or(level.indent);
            level.marker = paragraph.marker.over(&level.marker);
            let margin = self.emu(level.margin).clamp(0.0, width * 0.9);
            let indent = self.emu(level.indent).max(-margin);
            let label = labels[index].as_deref();
            let label = label.map(|label| self.label(label, paragraph, &level, text.shrink));
            // Маркер, которому не хватило выступа, отодвигает начало строки.
            let leading = match &label {
                Some(label) => (indent + label.size().x).max(0.0),
                None => indent.max(0.0),
            };
            let room = if text.wraps { width - margin } else { FREE };
            let job = self.job(paragraph, &level, text.shrink, room, leading);
            if index > 0 {
                let before = paragraph.before.or(level.before);
                y += self.gap(before, &level, text.shrink);
            }
            let halign = job.halign;
            let hangs = label.is_none() && indent < 0.0 && halign == Align::Min;
            let field = Field {
                stops: &paragraph.tabs.over(&level.tabs),
                margin,
                first: if hangs { indent } else { 0.0 },
                has_hanging: indent < 0.0,
                scale: self.scale,
            };
            let job = field.spread(self.ctx, job);
            let mut galley = self.ctx.fonts_mut(|fonts| fonts.layout_job(job));
            if hangs {
                // Висячий отступ: первая строка начинается левее остальных.
                let rows = &mut Arc::make_mut(&mut galley).rows;
                if let Some(row) = rows.first_mut() {
                    row.pos.x += indent;
                }
            }
            let x = left + margin;
            let x = match halign {
                Align::Min => x,
                Align::Center => x + (width - margin) / 2.0,
                Align::Max => x + width - margin,
            };
            let label = label.map(|label| {
                // Маркер стоит перед началом первой строки, где бы она ни была.
                let first = galley.rows.first().map_or(0.0, |row| row.rect().left());
                let start = match halign {
                    Align::Min => left + margin,
                    _ => x + first - leading,
                };
                (label, vec2(start + indent, y))
            });
            let height = galley.size().y;
            lines.push(Line {
                galley,
                corner: vec2(x, y),
                label,
            });
            y += height;
            if index + 1 < text.paragraphs.len() {
                let after = paragraph.after.or(level.after);
                y += self.gap(after, &level, text.shrink);
            }
        }
        let free = size.y - top - bottom - y;
        let shift = top
            + match text.anchor {
                Anchor::Top => 0.0,
                Anchor::Middle => free / 2.0,
                Anchor::Bottom => free,
            };
        for line in &mut lines {
            line.corner.y += shift;
            if let Some((_, corner)) = &mut line.label {
                corner.y += shift;
            }
        }
        Body {
            lines,
            height: y + top + bottom,
        }
    }

    fn gap(&self, spacing: Option<Spacing>, level: &LevelStyle, shrink: (u32, u32)) -> f32 {
        let keep = 1.0 - shrink.1 as f32 / 100_000.0;
        let points = match spacing {
            Some(Spacing::Exact(points)) => points as f32 / 100.0,
            Some(Spacing::Percent(percent)) => {
                let size = level.style.centipoints.unwrap_or(DEFAULT_CENTIPOINTS);
                size as f32 / 100.0 * 1.2 * percent as f32 / 100_000.0
            }
            None => 0.0,
        };
        points * keep * self.scale
    }

    fn job(
        &mut self,
        paragraph: &TextParagraph,
        level: &LevelStyle,
        shrink: (u32, u32),
        width: f32,
        leading: f32,
    ) -> LayoutJob {
        let mut job = LayoutJob {
            wrap: TextWrapping {
                max_width: width,
                ..TextWrapping::default()
            },
            keep_trailing_whitespace: true,
            round_output_to_gui: false,
            ..LayoutJob::default()
        };
        match paragraph.align.unwrap_or(level.align) {
            TextAlign::Center => job.halign = Align::Center,
            TextAlign::End => job.halign = Align::Max,
            TextAlign::Justify => job.justify = true,
            TextAlign::Start => {}
        }
        let spacing = paragraph.line.or(level.line);
        for run in &paragraph.runs {
            self.run(&mut job, run, level, shrink, spacing);
        }
        if job.text.is_empty() {
            let last = paragraph
                .runs
                .last()
                .map(|run| run.style.over(&level.style));
            let style = last.unwrap_or_else(|| level.style.clone());
            job.sections.clear();
            job.append("", 0.0, self.glyphs(&style, shrink, spacing));
        }
        if let Some(section) = job.sections.first_mut() {
            section.leading_space = leading;
        }
        job
    }

    /// Добавляет участок. Прописные и символьные буквы заменяются по одной,
    /// поэтому места каретки совпадают с текстом.
    fn run(
        &mut self,
        job: &mut LayoutJob,
        run: &TextRun,
        level: &LevelStyle,
        shrink: (u32, u32),
        spacing: Option<Spacing>,
    ) {
        let mut style = run.style.over(&level.style);
        if run.link.is_some() {
            style.color = Some(Color::theme(Slot::Link));
            style.underline = Some(true);
        }
        let mut text = run.text.replace(LINE_BREAK, "\n");
        // На макете вместо номера записан образец. Сам макет его и показывает.
        if run.is_number && self.number > 0 && run.text.contains('#') {
            text = self.number.to_string();
        }
        let font = style.font.clone().unwrap_or_default();
        if symbols::is_symbolic(&font) {
            text = text.chars().map(|c| symbols::plain(&font, c)).collect();
            style.font = None;
        }
        let caps = style.caps.unwrap_or(Caps::None);
        let glyphs = self.glyphs(&style, shrink, spacing);
        match caps {
            Caps::None => job.append(&text, 0.0, glyphs),
            Caps::All => job.append(&capital(&text), 0.0, glyphs),
            Caps::Small => {
                // Строчные буквы становятся прописными меньшего размера.
                let mut small = glyphs.clone();
                small.font_id.size *= 0.8;
                for part in text.split_inclusive(char::is_lowercase) {
                    let from = part.char_indices().last();
                    let from = from.filter(|(_, last)| last.is_lowercase());
                    let at = from.map_or(part.len(), |(at, _)| at);
                    let (large, lower) = part.split_at(at);
                    if !large.is_empty() {
                        job.append(large, 0.0, glyphs.clone());
                    }
                    if !lower.is_empty() {
                        job.append(&capital(lower), 0.0, small.clone());
                    }
                }
            }
        }
    }

    fn glyphs(
        &mut self,
        style: &TextStyle,
        shrink: (u32, u32),
        spacing: Option<Spacing>,
    ) -> TextFormat {
        let points = style.centipoints.unwrap_or(DEFAULT_CENTIPOINTS) as f32 / 100.0;
        let whole = (points * (1.0 - shrink.0 as f32 / 100_000.0) * self.scale).max(1.0);
        // Индексы мельче основного текста, но высота строки остаётся его.
        let is_raised = style.baseline.is_some_and(|shift| shift != 0);
        let size = if is_raised { whole * 0.65 } else { whole };
        let (bold, italic) = (style.bold == Some(true), style.italic == Some(true));
        let name = style.font.as_deref().unwrap_or("+mn-lt");
        let name = self.theme.font(name).or(Some("sans-serif"));
        let face = self.fonts.face(self.ctx, name, bold, italic);
        let font_id = FontId::new(size, face.family);
        let color = style.color.as_ref();
        let color = color.map_or(Color32::BLACK, |color| rgb(color.opaque(self.theme)));
        let mut glyphs = TextFormat {
            italics: face.slant,
            coords: face.coords,
            ..TextFormat::simple(font_id.clone(), color)
        };
        let line = Stroke::new((size / 14.0).max(1.0), color);
        if style.underline == Some(true) {
            glyphs.underline = line;
        }
        if style.strike == Some(true) {
            glyphs.strikethrough = line;
        }
        glyphs.valign = match style.baseline {
            Some(shift) if shift > 0 => Align::Min,
            _ => Align::Max,
        };
        let reduced = shrink.1 as f32 / 100_000.0;
        glyphs.line_height = match spacing {
            Some(Spacing::Exact(points)) => Some(points as f32 / 100.0 * self.scale),
            other => {
                let part = match other {
                    Some(Spacing::Percent(percent)) => percent as f32 / 100_000.0,
                    _ => 1.0,
                };
                let main = FontId::new(whole, font_id.family);
                let natural = self.ctx.fonts_mut(|fonts| fonts.row_height(&main));
                Some(natural * (part - reduced).max(0.1))
            }
        };
        glyphs
    }

    fn label(
        &mut self,
        label: &str,
        paragraph: &TextParagraph,
        level: &LevelStyle,
        shrink: (u32, u32),
    ) -> Arc<Galley> {
        // Маркер получает размер и цвет первого участка.
        let first = paragraph.runs.first();
        let mut style =
            first.map_or_else(|| level.style.clone(), |run| run.style.over(&level.style));
        (style.underline, style.italic) = (None, None);
        (style.strike, style.baseline, style.caps) = (None, None, None);
        let marker = &level.marker;
        if let Some(Some(color)) = &marker.color {
            style.color = Some(color.clone());
        }
        let size = style.centipoints.unwrap_or(DEFAULT_CENTIPOINTS);
        match marker.size.flatten() {
            Some(MarkerSize::Percent(share)) => {
                let share = f64::from(share.clamp(25_000, 400_000)) / 100_000.0;
                style.centipoints = Some((f64::from(size) * share).round() as u32);
            }
            Some(MarkerSize::Exact(size)) => style.centipoints = Some(size),
            None => {}
        }
        let mut label = label.to_owned();
        if let Some(Some(font)) = &marker.font {
            if symbols::is_symbolic(font) {
                label = label.chars().map(|c| symbols::plain(font, c)).collect();
                style.font = None;
            } else {
                style.font = Some(font.clone());
            }
        }
        let spacing = paragraph.line.or(level.line);
        let mut glyphs = self.glyphs(&style, shrink, spacing);
        // Маркер другого размера стоит на строке текста.
        let whole = TextStyle {
            centipoints: Some(size),
            ..style
        };
        glyphs.line_height = self.glyphs(&whole, shrink, spacing).line_height;
        glyphs.valign = Align::Max;
        let job = LayoutJob::single_section(label, glyphs);
        self.ctx.fonts_mut(|fonts| fonts.layout_job(job))
    }
}

/// Прописные буквы. Буква, у которой прописная пишется двумя знаками, остаётся.
fn capital(text: &str) -> String {
    let one = |letter: char| {
        let mut upper = letter.to_uppercase();
        match (upper.next(), upper.next()) {
            (Some(upper), None) => upper,
            _ => letter,
        }
    };
    text.chars().map(one).collect()
}

/// Маркеры и номера. Пустой абзац маркера не показывает и счёт не сбивает.
fn labels(paragraphs: &[TextParagraph], levels: &[LevelStyle]) -> Vec<Option<String>> {
    let mut counts = [0_u32; 256];
    // Счёт продолжают соседи с тем же видом и началом.
    let mut lists: [Option<&Count>; 256] = [None; 256];
    let mut output = Vec::with_capacity(paragraphs.len());
    for paragraph in paragraphs {
        let at = usize::from(paragraph.level);
        let inherited = levels.get(at).and_then(|level| level.bullet.as_ref());
        let bullet = match &paragraph.bullet {
            Some(own) => own.as_ref(),
            None => inherited,
        };
        if paragraph.is_empty() {
            output.push(None);
            continue;
        }
        counts[at + 1..].fill(0);
        lists[at + 1..].fill(None);
        output.push(match bullet {
            Some(Bullet::Number(own)) => {
                counts[at] = match lists[at] == Some(own) {
                    true => counts[at].saturating_add(1),
                    false => own.start,
                };
                lists[at] = Some(own);
                Some(own.label(counts[at]))
            }
            Some(Bullet::Text(text)) => {
                lists[at] = None;
                Some(text.clone())
            }
            None => {
                lists[at] = None;
                None
            }
        });
    }
    output
}

impl Body {
    /// Каретка перед символом абзаца.
    pub fn caret(&self, paragraph: usize, symbol: usize) -> Option<Rect> {
        let line = self.lines.get(paragraph)?;
        Some(caret::caret(&line.galley, symbol).translate(line.corner))
    }

    /// Абзац и символ, ближайшие к точке области.
    pub fn hit(&self, point: Vec2) -> Option<(usize, usize)> {
        let last = self.lines.len().checked_sub(1)?;
        let below = |line: &Line| point.y < line.corner.y + line.galley.size().y;
        let index = self.lines.iter().position(below).unwrap_or(last);
        let line = &self.lines[index];
        let height = line.galley.size().y;
        let y = (point.y - line.corner.y).clamp(0.5, (height - 0.5).max(0.5));
        let symbol = caret::hit(&line.galley, vec2(point.x - line.corner.x, y));
        Some((index, symbol))
    }

    /// Место в тексте под точкой.
    pub fn place(&self, point: Vec2, text: &[TextParagraph]) -> Option<Caret> {
        let (paragraph, symbol) = self.hit(point)?;
        let line = text.get(paragraph)?.text();
        Some(Caret::new(paragraph, ro_text::byte_at(&line, symbol)))
    }

    /// Соседняя строка на той же горизонтали, в том числе в другом абзаце.
    pub fn vertical(
        &self,
        paragraph: usize,
        symbol: usize,
        x: f32,
        down: bool,
    ) -> Option<(usize, usize)> {
        let line = self.lines.get(paragraph)?;
        let inside = caret::vertical(&line.galley, symbol, x - line.corner.x, down);
        if let Some(symbol) = inside {
            return Some((paragraph, symbol));
        }
        let next = match down {
            true => paragraph + 1,
            false => paragraph.checked_sub(1)?,
        };
        let line = self.lines.get(next)?;
        let rows = &line.galley.rows;
        let row = if down { rows.first() } else { rows.last() }?;
        let point = vec2(x - line.corner.x, row.rect().center().y);
        Some((next, caret::hit(&line.galley, point)))
    }
}

#[cfg(test)]
mod tests {
    use ro_slides::Digits;

    use super::*;

    #[test]
    fn numbers_restart_after_a_break() {
        let level = |bullet| LevelStyle {
            bullet,
            ..LevelStyle::default()
        };
        let levels = [
            level(Some(Bullet::Number("%.".into()))),
            level(Some(Bullet::Text("–".into()))),
        ];
        let paragraph = |text: &str, level, bullet| TextParagraph {
            level,
            bullet,
            ..TextParagraph::plain(text)
        };
        let text = [
            paragraph("раз", 0, None),
            paragraph("", 0, None),
            paragraph("внутри", 1, None),
            paragraph("два", 0, None),
            paragraph("без номера", 0, Some(None)),
            paragraph("снова", 0, None),
        ];
        let found = labels(&text, &levels);
        let shown: Vec<&str> = found
            .iter()
            .map(|label| label.as_deref().unwrap_or(""))
            .collect();
        assert_eq!(shown, ["1.", "", "–", "2.", "", "1."]);
    }

    #[test]
    fn numbers_start_where_the_paragraph_says() {
        let own = |sample: &str, digits, start| {
            let count = Count {
                digits,
                start,
                ..Count::from(sample)
            };
            Some(Some(Bullet::Number(count)))
        };
        let line = |bullet: &Option<Option<Bullet>>| TextParagraph {
            bullet: bullet.clone(),
            ..TextParagraph::plain("текст")
        };
        let sixth = own("%.", Digits::Arabic, 6);
        let letters = own("%)", Digits::SmallLetters, 26);
        let roman = own("(%)", Digits::Roman, 4);
        let text = [&sixth, &sixth, &letters, &letters, &roman].map(line);
        let found = labels(&text, &[]);
        let shown: Vec<&str> = found.iter().flatten().map(String::as_str).collect();
        assert_eq!(shown, ["6.", "7.", "z)", "aa)", "(IV)"]);
    }
}
