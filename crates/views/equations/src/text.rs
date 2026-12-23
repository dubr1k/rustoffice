//! Символы формулы: начертание и промежутки вокруг знаков.

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Context, FontId, pos2};
use ro_equations::Style;
use ro_view_kit::Fonts;

use crate::block::Block;

/// Шрифт формул Word не содержит наклонных букв, поэтому берётся его пара для
/// обычного текста.
const FONT: &str = "cambria";

/// Что стоит перед знаком. Минус после скобки или другого знака относится к
/// числу, и промежутки вокруг него не нужны.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Before {
    Nothing,
    Operand,
    Sign,
}

enum Kind {
    Binary,
    Relation,
    Comma,
    Open,
    Other,
}

fn kind(symbol: char) -> Kind {
    match symbol {
        '+' | '-' | '−' | '±' | '∓' | '×' | '÷' | '⋅' | '∗' | '∘' | '∙' | '⊕' | '⊗' | '∪' | '∩'
        | '∧' | '∨' | '∖' => Kind::Binary,
        '=' | '<' | '>' | '≤' | '≥' | '⩽' | '⩾' | '≠' | '≪' | '≫' | '≈' | '≡' | '∼' | '≃' | '≅'
        | '∝' | '→' | '←' | '↔' | '⇒' | '⇐' | '⇔' | '∈' | '∉' | '∋' | '⊂' | '⊃' | '⊆' | '⊇'
        | '⊥' | '∥' | '↦' | ':' => Kind::Relation,
        ',' | ';' => Kind::Comma,
        '(' | '[' | '{' | '⟨' | '⌊' | '⌈' => Kind::Open,
        _ => Kind::Other,
    }
}

/// Ширина пробельного знака в долях кегля.
fn blank(symbol: char) -> Option<f32> {
    Some(match symbol {
        '\u{2003}' => 1.0,
        '\u{2002}' => 0.5,
        '\u{2004}' => 0.333,
        '\u{205F}' => 0.222,
        '\u{2009}' => 0.167,
        symbol if symbol.is_whitespace() => 0.25,
        _ => return None,
    })
}

pub(crate) struct Letters<'a> {
    pub ctx: &'a Context,
    pub fonts: &'a mut Fonts,
    pub color: Color32,
}

impl Letters<'_> {
    /// Надпись с точными границами: высоту задают сами буквы, а не строка.
    pub fn word(&mut self, text: &str, bold: bool, italic: bool, em: f32) -> Block {
        let face = self.fonts.face(self.ctx, Some(FONT), bold, italic);
        let is_slanted = face.slant;
        let format = TextFormat {
            italics: face.slant,
            coords: face.coords,
            ..TextFormat::simple(FontId::new(em, face.family), self.color)
        };
        let mut job = LayoutJob::single_section(text.to_owned(), format);
        job.round_output_to_gui = false;
        let galley = self.ctx.fonts_mut(|fonts| fonts.layout_job(job));
        let mut output = Block::space(galley.size().x);
        let Some(row) = galley.rows.first() else {
            return output;
        };
        let Some(first) = row.glyphs.first() else {
            return output;
        };
        let base = row.pos.y + first.pos.y;
        for glyph in row.glyphs.iter().filter(|glyph| glyph.uv_rect.size.y > 0.0) {
            let top = row.pos.y + glyph.pos.y + glyph.uv_rect.offset.y;
            output.up = output.up.max(base - top);
            output.down = output.down.max(top + glyph.uv_rect.size.y - base);
            // Наклонная буква выступает вправо. egui наклоняет прямую на
            // четверть высоты. Без поправки индекс задел бы её.
            let lean = if is_slanted { 0.25 } else { 0.0 } * glyph.uv_rect.size.y;
            let right = glyph.pos.x + glyph.uv_rect.offset.x + glyph.uv_rect.size.x;
            output.width = output.width.max(right + lean);
        }
        output.text(pos2(0.0, -base), galley);
        output
    }

    /// Дописывает символы в строку. `is_tight` — уровень индексов, где
    /// промежутки вокруг знаков не ставят.
    pub fn append(
        &mut self,
        output: &mut Block,
        text: &str,
        style: Style,
        em: f32,
        is_tight: bool,
        mut before: Before,
    ) -> Before {
        if style == Style::Words {
            // Пробелы слов остаются на месте и у края надписи.
            output.append(self.word(&text.replace(' ', "\u{A0}"), false, false, em));
            return Before::Operand;
        }
        let bold = matches!(style, Style::Bold | Style::BoldItalic);
        let italic = matches!(style, Style::Italic | Style::BoldItalic);
        let mut word = String::new();
        let mut slanted = false;
        let wide = |part: f32| if is_tight { 0.0 } else { part * em };
        for symbol in text.chars() {
            let kind = kind(symbol);
            let (left, right) = match kind {
                Kind::Binary if before == Before::Operand => (0.2, 0.2),
                Kind::Relation => (0.26, 0.26),
                Kind::Comma => (0.0, 0.16),
                _ => (0.0, 0.0),
            };
            let is_plain = matches!(kind, Kind::Other | Kind::Open) && blank(symbol).is_none();
            let leans = italic && symbol.is_alphabetic();
            if !word.is_empty() && (!is_plain || leans != slanted) {
                output.append(self.word(&std::mem::take(&mut word), bold, slanted, em));
            }
            before = match kind {
                _ if blank(symbol).is_some() => before,
                Kind::Binary | Kind::Relation | Kind::Comma | Kind::Open => Before::Sign,
                Kind::Other => Before::Operand,
            };
            if let Some(width) = blank(symbol) {
                output.append(Block::space(width * em));
                continue;
            }
            if is_plain {
                word.push(symbol);
                slanted = leans;
                continue;
            }
            if output.width > 0.0 {
                output.append(Block::space(wide(left)));
            }
            let shown = if symbol == '-' { '−' } else { symbol };
            output.append(self.word(shown.encode_utf8(&mut [0; 4]), bold, false, em));
            output.append(Block::space(wide(right)));
        }
        if !word.is_empty() {
            output.append(self.word(&word, bold, slanted, em));
        }
        before
    }
}
