//! Общие настройки и знаки редакторов кода и макросов.
mod folds;
mod indentation;
pub use folds::Folds;
pub use indentation::shift;

use crate::{Colors, Icon, KindColor, paint_icon};
use egui::epaint::text::PlacedRow;
use egui::{Color32, Painter, Pos2, Rect, StrokeKind, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Indent {
    #[default]
    Auto,
    Two,
    Four,
    Tab,
}

impl Indent {
    pub fn step(self) -> &'static str {
        match self {
            Self::Two => "  ",
            Self::Tab => "\t",
            _ => "    ",
        }
    }

    pub fn width(self) -> usize {
        if self == Self::Two { 2 } else { 4 }
    }

    /// Образец ограничен началом файла. Важен первый уровень, а не
    /// количество пробелов в самой глубокой строке.
    pub fn detect(text: &str, fallback: Self) -> Self {
        let sample = &text[..text.floor_char_boundary(text.len().min(65536))];
        let mut smallest = usize::MAX;
        for line in sample.lines().take(256) {
            if line.trim().is_empty() {
                continue;
            }
            if line.starts_with('\t') {
                return Self::Tab;
            }
            let spaces = line.len() - line.trim_start_matches(' ').len();
            if spaces >= 2 && spaces.is_multiple_of(2) {
                smallest = smallest.min(spaces);
            }
        }
        match smallest {
            2 => Self::Two,
            4 => Self::Four,
            _ => fallback,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Style {
    pub indent: Indent,
    pub guides: bool,
    pub whitespace: bool,
    pub tinted: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            indent: Indent::Auto,
            guides: true,
            whitespace: false,
            tinted: false,
        }
    }
}

impl Style {
    pub fn accent(self, colors: &Colors) -> Color32 {
        if self.tinted {
            colors.kind(KindColor::Code)
        } else {
            colors.focus
        }
    }

    pub fn band(self, colors: &Colors) -> Color32 {
        colors.surface.lerp_to_gamma(
            self.accent(colors),
            if colors.is_dark { 0.105 } else { 0.085 },
        )
    }

    pub fn bracket(self, painter: &Painter, rect: Rect, colors: &Colors) {
        let ink = self.accent(colors);
        painter.rect_filled(rect, 2., ink.gamma_multiply(0.18));
        painter.rect_stroke(rect, 2., (1., ink), StrokeKind::Inside);
    }

    /// Рисуем по позициям глифов, без вставок в текст. Каретка и выделение
    /// остаются в тех же координатах, в том числе рядом с табуляцией.
    pub fn marks(self, painter: &Painter, row: &PlacedRow, at: Pos2, colors: &Colors, first: bool) {
        let rect = row.rect().translate(at.to_vec2());
        if (!self.whitespace && !self.guides) || !painter.clip_rect().intersects(rect) {
            return;
        }
        let ink = colors.weak.gamma_multiply(0.77);
        let mut leading = first && self.guides;
        let mut spaces = 0;
        for glyph in &row.glyphs {
            let x = rect.left() + glyph.pos.x;
            if x > painter.clip_rect().right() {
                break;
            }
            let w = glyph.advance_width;
            let is_tab = glyph.chr == '\t';
            if glyph.chr != ' ' && !is_tab {
                leading = false;
                if !self.whitespace {
                    break;
                }
                continue;
            }
            if leading {
                if spaces == 0 {
                    painter.vline(x, rect.y_range(), (1., colors.border));
                }
                spaces = if is_tab {
                    0
                } else {
                    (spaces + 1) % self.indent.width()
                };
            }
            if !self.whitespace || x + w < painter.clip_rect().left() {
                continue;
            }
            let y = rect.center().y;
            if is_tab {
                let tip = pos2(x + w * 0.85, y);
                let r = (rect.height() * 0.16).min(w * 0.18);
                painter.line_segment([pos2(x + w * 0.15, y), tip], (1., ink));
                for dy in [-r, r] {
                    painter.line_segment([tip, tip + vec2(-r, dy)], (1., ink));
                }
            } else {
                painter.circle_filled(pos2(x + w * 0.5, y), (w * 0.14).clamp(0.7, 1.8), ink);
            }
        }
    }

    pub fn chevron(self, painter: &Painter, rect: Rect, closed: bool, colors: &Colors) {
        let (icon, ink) = if closed {
            (Icon::ChevronRight, self.accent(colors))
        } else {
            (Icon::ChevronDown, colors.weak)
        };
        let size = rect.height().min(rect.width()).min(16.);
        paint_icon(
            painter,
            Rect::from_center_size(rect.center(), vec2(size, size)),
            icon,
            ink,
        );
    }
}

/// Сопоставление скобок в обе стороны. Вызывающая сторона пропускает строки
/// и комментарии своего языка.
pub fn opposite(c: u8) -> Option<u8> {
    Some(match c {
        b'(' => b')',
        b'[' => b']',
        b'{' => b'}',
        b')' => b'(',
        b']' => b'[',
        b'}' => b'{',
        _ => return None,
    })
}

pub fn partner(first: u8, symbols: impl Iterator<Item = (usize, u8)>) -> Option<usize> {
    let opens = |c| matches!(c, b'(' | b'[' | b'{');
    let mut stack = vec![opposite(first)?];
    for (at, c) in symbols {
        let Some(other) = opposite(c) else { continue };
        if opens(c) == opens(first) {
            if stack.len() >= 4096 {
                return None;
            }
            stack.push(other);
        } else if stack.pop() != Some(c) {
            return None;
        } else if stack.is_empty() {
            return Some(at);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pairs_respect_nesting_and_direction() {
        assert_eq!(partner(b'(', b"[{}])".iter().copied().enumerate()), Some(4));
        assert_eq!(partner(b')', b"][( ".iter().copied().enumerate()), Some(2));
        assert_eq!(partner(b'(', b"[)]".iter().copied().enumerate()), None);
    }
    #[test]
    fn indentation_uses_existing_source() {
        assert_eq!(Indent::detect("a\n    b\n  c", Indent::Four), Indent::Two);
        assert_eq!(Indent::detect("a\n\tb", Indent::Two), Indent::Tab);
        assert_eq!(Indent::detect("a", Indent::Two), Indent::Two);
    }
}
