//! Внешний вид FreeText. PDF Expert сам показывает текст из Contents и
//! сохраняет графику оформления из AP. Контуры букв он рисовал второй раз.

use ro_pdf::{Annotation, AnnotationKind, Frame, Page, TextBox};
use std::{collections::BTreeMap, fmt::Write as _};

use super::{STRUCTURE, look::Paper};
use crate::{
    PdfError,
    content::Spare,
    syntax::{Entries, Update},
};

pub(super) struct TextFont {
    codes: BTreeMap<char, u16>,
    reference: Option<String>,
}

// Шрифт использует один глиф для этих пробелов. В Contents исходная строка
// остаётся точной. Табуляция при отрисовке занимает четыре пробела.
fn glyph(ch: char) -> char {
    match ch {
        '\t' | '\u{a0}' | '\u{202f}' => ' ',
        other => other,
    }
}

impl TextFont {
    /// Один поднабор на все новые пометки, включая номера сотен страниц.
    pub fn build<'a>(
        pages: impl Iterator<Item = &'a Page>,
        update: &mut Update,
    ) -> Result<Self, PdfError> {
        let mut codes = BTreeMap::new();
        let marks = pages.flat_map(|p| &p.annotations);
        for mark in marks.filter(|m| m.origin.is_none() && m.kind == AnnotationKind::TextBox) {
            for ch in mark
                .contents
                .chars()
                .filter(|ch| !matches!(ch, '\n' | '\r'))
            {
                codes.insert(glyph(ch), 0);
            }
        }
        let mut font = Spare::new("RoText");
        for (&ch, code) in &mut codes {
            *code = font.code(ch).ok_or(PdfError::Unsupported(STRUCTURE))?.0;
        }
        let reference = font.is_used().then(|| font.write(update)).transpose()?;
        Ok(Self { codes, reference })
    }

    pub fn resources(&self) -> String {
        match &self.reference {
            Some(id) => format!("<</Font<</RoText {id}>>>>"),
            None => "<<>>".into(),
        }
    }

    pub fn draw(
        &self,
        paper: &Paper,
        annotation: &Annotation,
        text: &TextBox,
        color: &str,
        entries: &mut Entries,
    ) -> Result<String, PdfError> {
        let frame = Frame::new(&annotation.rect, text.turns);
        let size = f64::from(text.size) * paper.unit();
        // Стиль для сторонних редакторов хранится в однобайтной строке.
        entries.set("DA", format!("({color} rg /Helv {size:.3} Tf)"));
        entries.set("BS", "<</W 0>>");
        entries.set("IT", "/FreeTextTypeWriter");
        let angle = paper.angle(&frame);
        if angle != 0 {
            entries.set("Rotate", angle.to_string());
        }
        if self.reference.is_none() {
            return Ok(String::new());
        }
        entries.set("RustOfficeTextVersion", "2");
        let matrix = match angle {
            0 => "1 0 0 1",
            90 => "0 1 -1 0",
            180 => "-1 0 0 -1",
            _ => "0 -1 1 0",
        };
        let mut output = format!("BT {color} rg /RoText {size:.3} Tf\n");
        for line in text.lines(&annotation.contents, frame.width) {
            if line.text.is_empty() {
                continue;
            }
            let start = paper.pair(frame.point(line.x, line.y));
            let _ = write!(output, "{matrix} {start} Tm <");
            for ch in line.text.chars() {
                let code = self
                    .codes
                    .get(&glyph(ch))
                    .ok_or(PdfError::Unsupported(STRUCTURE))?;
                for _ in 0..if ch == '\t' { 4 } else { 1 } {
                    let _ = write!(output, "{code:04X}");
                }
            }
            output.push_str("> Tj\n");
        }
        output.push_str("ET");
        Ok(output)
    }
}
