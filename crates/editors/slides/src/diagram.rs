//! Схема SmartArt на слайде: общая модель схемы и её вид фигурами слайда.

use ro_figures::{Diagram, FigureChange, Side, Style};
use ro_i18n::Phrase;
use ro_shapes::{Color, Slot};

use crate::{
    Align, Anchor, BodyStyle, EMU_PER_POINT, EditError, Flow, Frame, Group, Inherited, Own,
    Presentation, Shape, ShapeId, ShapeKind, SlideId, SlidesTransaction, TextParagraph, TextRun,
    TextStyle,
};

impl Shape {
    pub fn new_diagram(name: &str, frame: Frame, diagram: Diagram) -> Self {
        let mut shape = Self {
            name: name.to_owned(),
            kind: ShapeKind::Diagram,
            frame,
            own: Own {
                frame: true,
                ..Own::default()
            },
            diagram: Some(Box::new(diagram)),
            ..Self::default()
        };
        shape.draw_diagram();
        shape
    }

    /// Обновляет вид схемы после правки узлов или рамки. У схемы из Office
    /// меняется только текст: остальное взято из её рисунка.
    pub fn draw_diagram(&mut self) {
        let Some(own) = &self.diagram else {
            return;
        };
        if own.kind().is_some() {
            self.preview = Some(drawn(own, self.frame));
            return;
        }
        let Some(group) = &mut self.preview else {
            return;
        };
        for node in &own.nodes {
            for (part, paragraph) in &node.spots {
                let text = group.shapes.get_mut(*part);
                let text = text.and_then(|shape| shape.text.as_mut()?.get_mut(*paragraph));
                if let Some(known) = text.filter(|known| known.text() != node.text) {
                    let style = known.runs.first().map(|run| run.style.clone());
                    known.runs = vec![TextRun {
                        text: node.text.clone(),
                        style: style.unwrap_or_default(),
                        ..TextRun::default()
                    }];
                }
            }
        }
    }
}

/// Фигуры схемы, которую раскладывает приложение, в рамке `frame`.
fn drawn(own: &Diagram, frame: Frame) -> Group {
    let (width, height) = (frame.width as f64, frame.height as f64);
    let point = EMU_PER_POINT as f64;
    let parts = own.parts((width / point, height / point));
    let side = |share: f64, whole: f64| (share * whole).round() as i64;
    let shapes = parts.iter().map(|part| {
        let (place, figure) = (part.frame, &part.figure);
        let mut shape = Shape {
            kind: match figure.is_line {
                true => ShapeKind::Line,
                false => ShapeKind::Figure,
            },
            geometry: figure.geometry.clone(),
            look: figure.look.clone(),
            frame: Frame {
                rotation: figure.rotation,
                flips: figure.flips,
                ..Frame::new(
                    side(place.x, width),
                    side(place.y, height),
                    side(place.width, width),
                    side(place.height, height),
                )
            },
            own: Own {
                frame: true,
                fill: true,
                line: true,
                effects: true,
                solid: true,
            },
            ..Shape::default()
        };
        if let Some(body) = &figure.body {
            shape.text = Some(body.paragraphs.iter().map(paragraph).collect());
            shape.body = BodyStyle {
                anchor: Some(match body.anchor {
                    ro_figures::Anchor::Top => Anchor::Top,
                    ro_figures::Anchor::Middle => Anchor::Middle,
                    ro_figures::Anchor::Bottom => Anchor::Bottom,
                }),
                insets: body.insets.map(Some),
                flow: Some(match body.flow {
                    ro_figures::Flow::Horizontal => Flow::Horizontal,
                    ro_figures::Flow::Down => Flow::Down,
                    ro_figures::Flow::Up => Flow::Up,
                }),
                wraps: Some(body.wraps),
                ..BodyStyle::default()
            };
        }
        shape.inherit(&Inherited::default());
        shape
    });
    Group {
        space: Frame::new(0, 0, frame.width, frame.height),
        shapes: shapes.collect(),
    }
}

fn paragraph(own: &ro_figures::Paragraph) -> TextParagraph {
    let runs = own.runs.iter().map(|run| TextRun {
        text: run.text.clone(),
        style: style(&run.style),
        ..TextRun::default()
    });
    TextParagraph {
        runs: runs.collect(),
        align: Some(match own.side {
            Side::Start => Align::Start,
            Side::Center => Align::Center,
            Side::End => Align::End,
            Side::Justify => Align::Justify,
        }),
        bullet: Some(None),
        ..TextParagraph::default()
    }
}

fn style(own: &Style) -> TextStyle {
    let color = own.color.clone();
    TextStyle {
        bold: Some(own.bold),
        italic: Some(own.italic),
        underline: Some(own.underline),
        strike: Some(own.strike),
        centipoints: Some(own.size),
        color: Some(color.unwrap_or_else(|| Color::theme(Slot::Dark1))),
        font: Some(own.font.clone().unwrap_or_else(|| "+mn-lt".to_owned())),
        ..TextStyle::default()
    }
}

impl Presentation {
    /// Схема или `None`, если фигура — не схема либо у неё нет рисунка.
    pub fn diagram(&self, slide: SlideId, shape: ShapeId) -> Option<&Diagram> {
        self.shape(slide, shape).ok()?.diagram.as_deref()
    }

    /// Меняет узлы, вид или цвет схемы.
    pub fn change_diagram(
        &self,
        slide: SlideId,
        shape: ShapeId,
        change: &FigureChange,
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.shape(slide, shape)?;
        let own = known.diagram.as_ref();
        let own = own.ok_or_else(|| EditError::NoText(known.name.clone()))?;
        let next = own.changed(change).map_err(EditError::Diagram)?;
        let label = Phrase::new("Правка схемы", "Change diagram");
        self.change_shape(slide, shape, label, |shape| {
            shape.diagram = Some(Box::new(next));
            shape.draw_diagram();
        })
    }
}
