//! Отделение простых строк на рабочей копии. В презентацию попадают
//! только пиксели фона и надписи, исходные потоки PDF не вкладываются.

use std::sync::Arc;

use ro_codecs::Limits;
use ro_i18n::Phrase;
use ro_pdf::{Page, Part, PdfSession, PdfTransaction, Rect, TextFragment};
use ro_pdf_format::PdfFile;
use ro_render_pdf::{Image, Renderer};
use ro_slides::{Anchor, EMU_PER_POINT, Frame, Shape, shapes::Color};
use ro_tasks::Cancel;

use crate::ExportError;

pub(super) struct Layers {
    background: Renderer,
    lines: Vec<Vec<TextFragment>>,
}

// Не создаём неограниченного числа фигур из отдельных букв. Плотная
// вёрстка, поля и повороты сохранятся единым снимком.
const MAX_LINES: usize = 128;
const MAX_SHAPES: usize = 4096;

fn simple(page: &Page) -> bool {
    if page.rotation != 0
        || !page.annotations.is_empty()
        || page.has_form_data
        || !page.widgets.is_empty()
        || !page.ocr.is_empty()
        || page.text.is_empty()
        || page.text.len() > MAX_LINES
    {
        return false;
    }
    page.text.iter().enumerate().all(|(index, line)| {
        let r = line.rect;
        r.is_finite()
            && r.width > 0.
            && r.height > 0.
            && r.x >= 0.
            && r.y >= 0.
            && r.right() <= page.width
            && r.bottom() <= page.height
            && !line.is_blank()
            && !line.is_upright()
            && line.text.len() <= 2048
            && !line
                .text
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{fffd}'..='\u{ffff}'))
            && !page.text[..index]
                .iter()
                .any(|other| r.intersects(&other.rect))
            && !page.images.iter().any(|image| r.intersects(image))
    })
}

impl Layers {
    pub(super) fn prepare(bytes: Arc<[u8]>, cancel: &Cancel) -> Result<Option<Self>, ExportError> {
        cancel.check()?;
        let Ok((file, model)) = PdfFile::open(bytes, Limits::default()) else {
            return Ok(None);
        };
        let mut lines = vec![Vec::new(); model.pages.len()];
        let mut edits = Vec::new();
        for (index, page) in model.pages.iter().enumerate() {
            cancel.check()?;
            if edits.len() + page.text.len() > MAX_SHAPES || !simple(page) {
                continue;
            }
            let start = edits.len();
            for line in 0..page.text.len() {
                let Ok(edit) = model.remove_part(index, Part::Line(line)) else {
                    edits.truncate(start);
                    break;
                };
                edits.extend(edit.operations);
            }
            if edits.len() > start {
                lines[index] = page.text.clone();
            }
        }
        if edits.is_empty() {
            return Ok(None);
        }
        let mut copy = PdfSession::new(model);
        let label = Phrase::new("Фон слайдов", "Slide backgrounds");
        if copy.commit(PdfTransaction::new(label, edits)).is_err() {
            return Ok(None);
        }
        cancel.check()?;
        // write повторно читает PDF и проверяет, что удалённых строк в нём нет.
        let Ok(clean) = file.write(copy.model()) else {
            return Ok(None);
        };
        cancel.check()?;
        Ok(Renderer::open(Arc::from(clean))
            .ok()
            .map(|background| Self { background, lines }))
    }

    pub(super) fn separate(
        &self,
        index: usize,
        scale: f32,
        area: Frame,
        original: &Image,
        name: &str,
    ) -> Option<(Image, Vec<Shape>)> {
        let lines = self.lines.get(index)?;
        // Одновременно нужны два растра. Для больших листов оставляем исходный.
        if lines.is_empty() || original.pixels.len() > 64 * 1024 * 1024 {
            return None;
        }
        let (width, height) = self.background.size(index).ok()?;
        let clean = self.background.page(index, scale).ok()?;
        if clean.width != original.width || clean.height != original.height {
            return None;
        }
        let x = |v: f32| (v / width * area.width as f32).round() as i64;
        let y = |v: f32| (v / height * area.height as f32).round() as i64;
        let mut shapes = Vec::with_capacity(lines.len());
        for (i, line) in lines.iter().enumerate() {
            let r = line.rect;
            let color = visible_ink(original, &clean, r, scale)?;
            let frame = Frame::new(area.x + x(r.x), area.y + y(r.y), x(r.width), y(r.height));
            let size = (frame.height * 100 / EMU_PER_POINT) as u32;
            if !(100..=400000).contains(&size) || frame.width <= 0 {
                return None;
            }
            let mut shape = Shape::text_box(&format!("{name} · {}", i + 1), frame, &line.text);
            shape.body.insets = [Some(0); 4];
            shape.body.anchor = Some(Anchor::Middle);
            shape.body.wraps = Some(false);
            shape.body.grows = false;
            let run = shape.text.as_mut()?.first_mut()?.runs.first_mut()?;
            run.style.centipoints = Some(size);
            run.style.color = Some(Color::rgb(color));
            shapes.push(shape);
        }
        Some((clean, shapes))
    }
}

// Одной геометрии текста недостаточно. Белая надпись или перекрытый
// прямоугольником текст не должны проявиться при разделении слоёв.
// Проверяем видимый след строки и чистый белый фон под всем её прямоугольником.
fn visible_ink(original: &Image, clean: &Image, rect: Rect, scale: f32) -> Option<[u8; 3]> {
    let x0 = (rect.x * scale).floor() as usize;
    let x1 = ((rect.right() * scale).ceil() as usize).min(clean.width);
    let y0 = (rect.y * scale).floor() as usize;
    let y1 = ((rect.bottom() * scale).ceil() as usize).min(clean.height);
    let height = y1.checked_sub(y0)?;
    if height < 5 || x1 <= x0 {
        return None;
    }
    let mut previous = x0;
    let mut ink = None;
    let mut darkest = 255;
    for x in x0..x1 {
        for y in y0..y1 {
            let offset = (y * clean.width + x) * 4;
            if clean.pixels[offset..offset + 3] != [255; 3] {
                return None;
            }
            let rgb = &original.pixels[offset..offset + 3];
            let brightness = *rgb.iter().min()?;
            if brightness < 215 {
                // Края строки должны быть видны, внутри допустимы пробелы.
                let gap = if ink.is_none() {
                    (height / 3).max(2)
                } else {
                    height * 3 / 4
                };
                if x - previous > gap {
                    return None;
                }
                previous = x;
                if brightness < darkest {
                    darkest = brightness;
                    ink = Some([rgb[0], rgb[1], rgb[2]]);
                }
            }
        }
    }
    ink.filter(|_| x1 - previous <= (height / 3).max(2) + 1)
}
