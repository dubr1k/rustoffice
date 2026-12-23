//! Табуляция на слайде. Знак занимает в строке столько места, чтобы текст после
//! него встал на позицию, поэтому число символов и место каретки не меняются.

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, Context, FontFamily, FontId};
use ro_slides::{EMU_PER_POINT, TabKind, TabStop, Tabs};

/// Шаг PowerPoint, если его не задали: дюйм.
const STEP: i64 = 914_400;
/// Абзац с большим числом знаков показывается с обычными пробелами, чтобы
/// вёрстка не росла квадратично.
const MAX_MARKS: usize = 128;

/// Поле, в котором стоят позиции.
pub(crate) struct Field<'a> {
    pub stops: &'a Tabs,
    /// Начало строк от края текста фигуры в точках экрана.
    pub margin: f32,
    /// Сдвиг первой строки, который добавится после вёрстки.
    pub first: f32,
    /// Выступ сам служит позицией: так выравнивают пункты, набранные руками.
    pub has_hanging: bool,
    pub scale: f32,
}

impl Field<'_> {
    /// Заменяет ширину каждого знака табуляции.
    pub fn spread(&self, ctx: &Context, job: LayoutJob) -> LayoutJob {
        let marks = job.text.matches('\t').count();
        // У строк посередине и справа начало зависит от их длины.
        if marks == 0 || marks > MAX_MARKS || job.halign != Align::Min {
            return job;
        }
        let parts = parts(&job);
        let mut output = LayoutJob {
            text: String::new(),
            sections: Vec::new(),
            ..job
        };
        for (index, (text, leading, format)) in parts.iter().enumerate() {
            if text != "\t" {
                output.append(text, *leading, format.clone());
                continue;
            }
            let mut before = output.clone();
            // Без текста вёрстка не покажет, где начнётся знак.
            let x = match before.text.is_empty() {
                true => *leading + self.first,
                false => {
                    before.justify = false;
                    self.end_of(ctx, before)
                }
            };
            let width = self.space(ctx, x, output.wrap.max_width, &parts[index + 1..]);
            output.append(text, *leading, spacer(ctx, width, format));
        }
        output
    }

    /// Где закончилась последняя строка набранного текста.
    fn end_of(&self, ctx: &Context, before: LayoutJob) -> f32 {
        if before.text.ends_with('\n') {
            return 0.0;
        }
        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(before));
        let shift = if galley.rows.len() == 1 {
            self.first
        } else {
            0.0
        };
        let last = galley.rows.last();
        let end = last.and_then(|row| Some(row.pos.x + row.glyphs.last()?.max_x()));
        end.unwrap_or(0.0) + shift
    }

    fn space(&self, ctx: &Context, x: f32, room: f32, following: &[Part]) -> f32 {
        let pixel = 1.0 / ctx.pixels_per_point();
        // Знак, которому не хватило места, уходит на следующую строку.
        let x = if x + pixel >= room { 0.0 } else { x };
        let (target, kind) = self.next(x);
        let (whole, anchor) = match kind {
            TabKind::Start => (0.0, 0.0),
            kind => measure(ctx, following, kind),
        };
        let space = target - anchor - x;
        space.min(room - whole - x - pixel).max(pixel)
    }

    /// Ближайшая позиция правее `x`, считая от начала строк.
    fn next(&self, x: f32) -> (f32, TabKind) {
        let place = |at: i64| (at as f64 / EMU_PER_POINT as f64) as f32 * self.scale - self.margin;
        let stops = self.stops.stops.iter().flatten();
        let own = stops.map(|stop: &TabStop| (place(stop.at), stop.kind));
        let hanging = self.has_hanging.then_some((0.0, TabKind::Start));
        let found = own.chain(hanging).filter(|(at, _)| *at > x + 0.5);
        let nearest = found.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.unwrap_or_else(|| {
            let step = self.stops.step.filter(|step| *step > 0).unwrap_or(STEP);
            let step = (place(step) + self.margin).max(1.0);
            let passed = ((x + 0.5 + self.margin) / step).floor();
            ((passed + 1.0) * step - self.margin, TabKind::Start)
        })
    }
}

/// Кусок текста одного вида или отдельный знак табуляции.
type Part = (String, f32, TextFormat);

fn parts(job: &LayoutJob) -> Vec<Part> {
    let mut output = Vec::new();
    for section in &job.sections {
        let range = section.byte_range.start.0..section.byte_range.end.0;
        let mut leading = section.leading_space;
        for piece in job.text[range].split_inclusive('\t') {
            let text = piece.strip_suffix('\t');
            for part in [
                text.unwrap_or(piece),
                if text.is_some() { "\t" } else { "" },
            ] {
                if !part.is_empty() {
                    let own = std::mem::take(&mut leading);
                    output.push((part.to_owned(), own, section.format.clone()));
                }
            }
        }
    }
    output
}

/// Ширина текста до следующего знака и точка, которая встаёт на позицию.
fn measure(ctx: &Context, following: &[Part], kind: TabKind) -> (f32, f32) {
    let mut job = LayoutJob {
        keep_trailing_whitespace: true,
        round_output_to_gui: false,
        ..LayoutJob::default()
    };
    // До разделителя дробной части или до конца текста.
    let mut head = None;
    for (text, _, format) in following.iter().take_while(|(text, ..)| text != "\t") {
        let line = text.split('\n').next().unwrap_or_default();
        if head.is_none()
            && let Some(at) = line.find(['.', ','])
        {
            let mut before = job.clone();
            before.append(&line[..at], 0.0, format.clone());
            head = Some(before);
        }
        job.append(line, 0.0, format.clone());
        if line.len() < text.len() {
            break;
        }
    }
    let width = |job: LayoutJob| match job.text.is_empty() {
        true => 0.0,
        false => ctx.fonts_mut(|fonts| fonts.layout_job(job)).size().x,
    };
    let whole = width(job);
    let anchor = match kind {
        TabKind::Center => whole / 2.0,
        TabKind::Decimal => head.map_or(whole, width),
        _ => whole,
    };
    (whole, anchor)
}

/// Знак табуляции заданной ширины. Подчёркивание остаётся видимым.
fn spacer(ctx: &Context, width: f32, format: &TextFormat) -> TextFormat {
    let sample = FontId::new(100.0, FontFamily::Proportional);
    let own = ctx.fonts_mut(|fonts| fonts.glyph_width(&sample, '\t'));
    let size = sample.size * width / own.max(1.0);
    TextFormat {
        line_height: format.line_height,
        valign: format.valign,
        underline: format.underline,
        strikethrough: format.strikethrough,
        ..TextFormat::simple(FontId::new(size, sample.family), Color32::TRANSPARENT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_after_a_tab_stands_on_its_stop() {
        let inch = |count: i64, kind| TabStop {
            at: count * STEP,
            kind,
        };
        let tabs = Tabs {
            step: Some(STEP / 2),
            stops: Some(vec![inch(2, TabKind::Start), inch(4, TabKind::End)]),
        };
        let mut stage = ro_stage::Stage::new(800.0, 800.0);
        stage.frame(vec![], |ui| {
            let format = TextFormat::simple(FontId::proportional(18.0), Color32::BLACK);
            let mut job = LayoutJob::single_section("Имя:\tДа\t15\tещё".to_owned(), format);
            job.wrap.max_width = 600.0;
            let field = Field {
                stops: &tabs,
                margin: 36.0,
                first: 0.0,
                has_hanging: false,
                scale: 1.0,
            };
            let job = field.spread(ui.ctx(), job);
            assert_eq!(job.text, "Имя:\tДа\t15\tещё");
            let galley = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
            let glyphs = &galley.rows[0].glyphs;
            // Первая позиция — слева от текста, вторая — справа, дальше шаг.
            let places = [
                (glyphs[5].pos.x, 108.0),
                (glyphs[9].max_x(), 252.0),
                (glyphs[11].pos.x, 288.0),
            ];
            for (x, expected) in places {
                assert!((x - expected).abs() < 1.5, "{x} вместо {expected}");
            }
        });
    }
}
