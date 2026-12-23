//! Фигура общей модели. Текст внутри добавляет формат-владелец.

use ro_figures::{Anchor, Body, Figure, Flow, Paragraph, Run, Side, Style, TURN};
use ro_shapes::Color;

use crate::{Paint, Shape, geometry, id, line_color};

/// Номер надписи среди готовых фигур.
const TEXT_BOX: u16 = 202;

impl Shape<'_> {
    pub fn is_text_box(&self) -> bool {
        self.kind == TEXT_BOX
    }

    pub fn is_line(&self) -> bool {
        self.is_connector() || matches!(self.kind, 20 | 32..=40)
    }

    /// Объект WordArt: текст лежит в свойствах, а не в документе.
    pub fn is_word_art(&self) -> bool {
        matches!(self.kind, 24..=31 | 136..=175)
    }

    /// Стоит ли фигура на боку. Её место записано тогда для повёрнутой рамки.
    pub fn is_sideways(&self) -> bool {
        let turn = self.rotation();
        (45.0..135.0).contains(&turn) || (225.0..315.0).contains(&turn)
    }

    /// Поля, направление и место текста. Абзацы пустые.
    pub fn body(&self) -> Body {
        let own = &self.properties;
        let usual = Body::default();
        let inset = |at: usize, id: u16| own.signed(id).map_or(usual.insets[at], i64::from);
        Body {
            paragraphs: Vec::new(),
            anchor: match own.number(id::ANCHOR).unwrap_or(0) {
                1 | 4 => Anchor::Middle,
                2 | 5 | 7 | 9 => Anchor::Bottom,
                _ => Anchor::Top,
            },
            insets: [
                inset(0, id::TEXT_LEFT),
                inset(1, id::TEXT_TOP),
                inset(2, id::TEXT_RIGHT),
                inset(3, id::TEXT_BOTTOM),
            ],
            wraps: own.number(id::WRAP) != Some(2),
            flow: match own.number(id::FLOW).unwrap_or(0) {
                1 | 3 | 5 => Flow::Down,
                2 => Flow::Up,
                _ => Flow::Horizontal,
            },
        }
    }

    /// Фигура размером `size` в любых единицах.
    pub fn figure(&self, size: (f64, f64), paint: &dyn Paint) -> Figure {
        let (geometry, is_upturned) = geometry(self, size);
        let (across, down) = self.flips();
        let is_line = self.is_line();
        let turn = self.rotation() / 360.0 * TURN as f64;
        let mut figure = Figure {
            geometry,
            look: self.look(paint),
            rotation: turn.round() as i64,
            flips: (across, down != is_upturned),
            is_line,
            is_text_box: self.is_text_box(),
            body: None,
        };
        if self.is_word_art() {
            figure.is_text_box = true;
            figure.body = Some(self.word_art(paint));
            figure.look.fill = ro_shapes::Fill::None;
            figure.look.line = ro_shapes::Line::default();
        }
        figure
    }

    /// Текст WordArt обычной надписью: изгиб строки модель не хранит.
    fn word_art(&self, paint: &dyn Paint) -> Body {
        let own = &self.properties;
        let fill = self.fill(paint);
        let color = fill
            .color()
            .cloned()
            .unwrap_or_else(|| Color::rgb(line_color(own, paint)));
        let size = own.fraction(id::ART_SIZE).unwrap_or(36.0);
        let style = Style {
            color: Some(color),
            font: own.text(id::ART_FONT),
            ..Style::sized((size.clamp(1.0, 4000.0) * 100.0) as u32)
        };
        let text = own.text(id::ART_TEXT).unwrap_or_default();
        let lines = text.split(['\r', '\n']).filter(|line| !line.is_empty());
        let paragraphs = lines.map(|line| {
            let run = Run {
                text: line.to_owned(),
                style: style.clone(),
            };
            Paragraph::new(Side::Center, vec![run], style.clone())
        });
        Body {
            paragraphs: paragraphs.collect(),
            anchor: Anchor::Middle,
            wraps: false,
            ..Body::default()
        }
    }
}
