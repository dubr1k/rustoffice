//! Правка фигуры. Не указанное остаётся прежним.

use ro_i18n::Phrase;
use ro_shapes::{Arrow, ArrowKind, Color, Dash, Fill, Geometry, LookChange, preset_names};

use crate::{Anchor, Figure, Side, TURN};

const LINE_TEXT: Phrase = Phrase::new(
    "у линии нет места для текста",
    "a line has no room for text",
);
const CONTROL: Phrase = Phrase::new(
    "уберите управляющие символы из текста фигуры",
    "remove control characters from the shape text",
);
const LONG: Phrase = Phrase::new(
    "текст фигуры длиннее 32 767 символов",
    "the shape text is longer than 32,767 characters",
);
const NAME: Phrase = Phrase::new("такой готовой фигуры нет", "there is no such preset shape");
const FORM: Phrase = Phrase::new(
    "линию нельзя заменить фигурой, а фигуру — линией",
    "a line cannot become a shape and a shape cannot become a line",
);
const SIZE: Phrase = Phrase::new(
    "кегль от 1 до 4000 пунктов",
    "font size must be between 1 and 4000 points",
);
const WIDTH: Phrase = Phrase::new(
    "толщина линии от 0 до 1584 пунктов",
    "line width must be between 0 and 1584 points",
);

/// Столько символов Excel хранит в ячейке и в надписи.
const LONGEST: usize = 32_767;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FigureChange {
    /// Имя готовой фигуры.
    pub geometry: Option<String>,
    pub fill: Option<Fill>,
    pub line: Option<Fill>,
    /// Толщина линии в EMU.
    pub width: Option<i64>,
    pub dash: Option<Dash>,
    /// Наконечники в начале и в конце.
    pub arrows: Option<(Option<ArrowKind>, Option<ArrowKind>)>,
    pub looks: Vec<LookChange>,
    pub text: Option<String>,
    /// Кегль в сотых долях пункта.
    pub size: Option<u32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub color: Option<Color>,
    pub font: Option<String>,
    pub side: Option<Side>,
    pub anchor: Option<Anchor>,
    pub rotation: Option<i64>,
    pub flips: Option<(bool, bool)>,
}

impl FigureChange {
    fn is_textual(&self) -> bool {
        self.text.is_some()
            || self.size.is_some()
            || self.bold.is_some()
            || self.italic.is_some()
            || self.underline.is_some()
            || self.color.is_some()
            || self.font.is_some()
            || self.side.is_some()
            || self.anchor.is_some()
    }
}

impl Figure {
    /// Фигура после правки. При ошибке прежняя остаётся как есть.
    pub fn changed(&self, change: &FigureChange) -> Result<Self, Phrase> {
        let mut next = self.clone();
        if let Some(name) = &change.geometry {
            if !preset_names().contains(&name.as_str()) {
                return Err(NAME);
            }
            let geometry = Geometry::preset(name);
            if geometry.is_open() != self.is_line {
                return Err(FORM);
            }
            next.geometry = geometry;
        }
        next.restyle(change)?;
        if let Some(rotation) = change.rotation {
            next.rotation = rotation.rem_euclid(TURN);
        }
        next.flips = change.flips.unwrap_or(next.flips);
        if change.is_textual() {
            next.reword(change)?;
        }
        Ok(next)
    }

    fn restyle(&mut self, change: &FigureChange) -> Result<(), Phrase> {
        let look = &mut self.look;
        if let Some(fill) = &change.fill {
            look.fill = fill.clone();
        }
        let line = &mut look.line;
        if let Some(fill) = &change.line {
            line.fill = fill.clone();
            if !fill.is_none() && line.width == 0 {
                line.width = 9_525;
            }
        }
        if let Some(width) = change.width {
            if !(0..=20_116_800).contains(&width) {
                return Err(WIDTH);
            }
            line.width = width;
        }
        line.dash = change.dash.unwrap_or(line.dash);
        if let Some((head, tail)) = change.arrows {
            line.head = head.map(Arrow::new);
            line.tail = tail.map(Arrow::new);
        }
        for change in &change.looks {
            look.change(change);
        }
        Ok(())
    }

    fn reword(&mut self, change: &FigureChange) -> Result<(), Phrase> {
        if self.is_line {
            return Err(LINE_TEXT);
        }
        let body = self.body.get_or_insert_with(|| {
            let base = Self::new(Geometry::preset("rect"), 1100);
            base.body.unwrap_or_default()
        });
        if let Some(text) = &change.text {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            let is_bad = |symbol: char| symbol.is_control() && !matches!(symbol, '\n' | '\t');
            if text.chars().any(is_bad) {
                return Err(CONTROL);
            }
            if text.chars().count() > LONGEST {
                return Err(LONG);
            }
            body.set_text(&text);
        }
        if change
            .size
            .is_some_and(|size| !(100..=400_000).contains(&size))
        {
            return Err(SIZE);
        }
        for paragraph in &mut body.paragraphs {
            paragraph.side = change.side.unwrap_or(paragraph.side);
            paragraph.restyle(|style| {
                style.size = change.size.unwrap_or(style.size);
                style.bold = change.bold.unwrap_or(style.bold);
                style.italic = change.italic.unwrap_or(style.italic);
                style.underline = change.underline.unwrap_or(style.underline);
                if let Some(color) = &change.color {
                    style.color = Some(color.clone());
                }
                if let Some(font) = &change.font {
                    style.font = Some(font.clone()).filter(|font| !font.is_empty());
                }
            });
        }
        body.anchor = change.anchor.unwrap_or(body.anchor);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> FigureChange {
        FigureChange {
            text: Some(value.to_owned()),
            ..FigureChange::default()
        }
    }

    #[test]
    fn text_keeps_the_look_of_untouched_paragraphs() {
        let figure = Figure::text_box(1100).changed(&text("one\ntwo")).unwrap();
        let bold = FigureChange {
            bold: Some(true),
            ..text("one")
        };
        let bold = figure.changed(&bold).unwrap();
        let longer = bold.changed(&text("one\nthree")).unwrap();
        let body = longer.body.unwrap();
        assert_eq!(body.text(), "one\nthree");
        assert!(body.paragraphs.iter().all(|own| own.style().bold));
    }

    #[test]
    fn a_line_takes_no_text_and_keeps_its_form() {
        let arrow = Figure::arrow(1100);
        assert!(arrow.is_line);
        assert!(arrow.changed(&text("no")).is_err());
        let form = FigureChange {
            geometry: Some("rect".to_owned()),
            ..FigureChange::default()
        };
        assert!(arrow.changed(&form).is_err());
    }
}
