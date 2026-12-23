//! Диаграмма группой обычных фигур: PowerPoint 97–2003 хранил диаграммы
//! объектами отдельной программы.

use std::sync::Arc;

use ro_slides::charts::{Anchor as Side, Mark, Scene};
use ro_slides::figures::Figure;
use ro_slides::shapes::{
    Color, ColorChange, Definition, Fill, Geometry, Line, Look, PathDefinition, Shade, Step,
};
use ro_slides::{
    Align, Anchor, EMU_PER_POINT, Flow, Frame, LevelStyle, Shape, TextParagraph, TextRun, TextStyle,
};

use super::page::Page;
use super::shapes::{OTHER, body};
use crate::ids;

const EMU: f64 = EMU_PER_POINT as f64;
/// Непрозрачность пузырька.
const BUBBLE: i32 = 60_000;
/// Четверть оборота против часовой стрелки.
const UPRIGHT: i64 = 16_200_000;

fn number(value: f64) -> String {
    format!("{}", (value * 1e6).round() / 1e6)
}

fn solid(color: Color, line: Option<Color>, width: f64) -> Look {
    Look {
        fill: Fill::Solid(color),
        line: line.map(|own| stroke(own, width)).unwrap_or_default(),
        ..Look::default()
    }
}

fn stroke(color: Color, width: f64) -> Line {
    Line {
        fill: Fill::Solid(color),
        width: (width * EMU).round() as i64,
        ..Line::default()
    }
}

fn plain(geometry: Geometry, look: Look, is_line: bool) -> Figure {
    Figure {
        geometry,
        look,
        rotation: 0,
        flips: (false, false),
        is_line,
        is_text_box: false,
        body: None,
    }
}

/// Место прямоугольника на слайде. Величины — в пунктах от угла диаграммы.
fn area(frame: &Frame, (x, y): (f64, f64), (width, height): (f64, f64)) -> Frame {
    let emu = |own: f64| (own * EMU).round() as i64;
    let size = (emu(width.max(0.0)), emu(height.max(0.0)));
    Frame::new(frame.x + emu(x), frame.y + emu(y), size.0, size.1)
}

/// Контур по точкам: угол, размер и сама фигура.
fn path(points: &[(f64, f64)], is_closed: bool) -> ((f64, f64), (f64, f64), Geometry) {
    let bound = |own: fn(&(f64, f64)) -> f64| {
        let own = points.iter().map(own);
        own.fold((f64::MAX, f64::MIN), |(from, to), own| {
            (from.min(own), to.max(own))
        })
    };
    let ((left, right), (top, bottom)) = (bound(|own| own.0), bound(|own| own.1));
    let emu = |own: f64| (own * EMU).round() as i64;
    let steps = points.iter().enumerate().map(|(at, (x, y))| {
        let point = [emu(x - left).to_string(), emu(y - top).to_string()];
        match at {
            0 => Step::Move(point),
            _ => Step::Line(point),
        }
    });
    let mut steps: Vec<Step> = steps.collect();
    if is_closed {
        steps.push(Step::Close);
    }
    let size = (right - left, bottom - top);
    let geometry = Geometry::Custom(Arc::new(Definition {
        paths: vec![PathDefinition {
            width: Some(emu(size.0).max(1)),
            height: Some(emu(size.1).max(1)),
            shade: if is_closed {
                Shade::Normal
            } else {
                Shade::None
            },
            is_stroked: true,
            steps,
        }],
        ..Definition::default()
    }));
    ((left, top), size, geometry)
}

impl Page<'_, '_> {
    pub fn chart(&mut self, own: &Shape) -> Vec<u8> {
        let mut output = Vec::new();
        let Some(chart) = &own.chart else {
            return output;
        };
        let frame = &own.frame;
        let size = (frame.width as f64 / EMU, frame.height as f64 / EMU);
        let scene = Scene::build(chart, size.0, size.1, &number);
        for mark in &scene.marks {
            match mark {
                Mark::Rect {
                    x,
                    y,
                    width,
                    height,
                    paint,
                } => {
                    let look = solid(Color::rgb(chart.color(*paint)), None, 0.0);
                    let place = area(frame, (*x, *y), (*width, *height));
                    let figure = plain(Geometry::default(), look, false);
                    self.part(&figure, &place, None, &mut output);
                }
                Mark::Line {
                    points,
                    width,
                    paint,
                } => {
                    if points.len() < 2 {
                        continue;
                    }
                    let (corner, size, geometry) = path(points, false);
                    let look = Look {
                        line: stroke(Color::rgb(chart.color(*paint)), *width),
                        ..Look::default()
                    };
                    let place = area(frame, corner, size);
                    self.part(&plain(geometry, look, true), &place, None, &mut output);
                }
                Mark::Sector { points, paint } | Mark::Polygon { points, paint } => {
                    if points.len() < 3 {
                        continue;
                    }
                    let (corner, size, geometry) = path(points, true);
                    let look = solid(Color::rgb(chart.color(*paint)), None, 0.0);
                    let place = area(frame, corner, size);
                    self.part(&plain(geometry, look, false), &place, None, &mut output);
                }
                Mark::Dot {
                    x,
                    y,
                    radius,
                    paint,
                }
                | Mark::Bubble {
                    x,
                    y,
                    radius,
                    paint,
                } => {
                    let color = Color::rgb(chart.color(*paint));
                    let look = match mark {
                        Mark::Bubble { .. } => {
                            let clear = color.clone().with(ColorChange::Alpha, BUBBLE);
                            solid(clear, Some(color), 1.0)
                        }
                        _ => solid(color, None, 0.0),
                    };
                    let side = radius * 2.0;
                    let place = area(frame, (x - radius, y - radius), (side, side));
                    let figure = plain(Geometry::preset("ellipse"), look, false);
                    self.part(&figure, &place, None, &mut output);
                }
                Mark::Text {
                    x,
                    y,
                    size,
                    anchor,
                    text,
                    paint,
                } => {
                    let color = Color::rgb(chart.color(*paint));
                    self.label(
                        frame,
                        (*x, *y),
                        (*size, *anchor, 0),
                        (text, color),
                        &mut output,
                    );
                }
                Mark::Upright {
                    x,
                    y,
                    size,
                    text,
                    paint,
                } => {
                    let color = Color::rgb(chart.color(*paint));
                    let look = (*size, Side::Middle, UPRIGHT);
                    self.label(frame, (*x, *y), look, (text, color), &mut output);
                }
            }
        }
        output
    }

    /// Подпись. Точка — край или середина строки, как у самой диаграммы.
    fn label(
        &mut self,
        frame: &Frame,
        (x, y): (f64, f64),
        (size, side, rotation): (f64, Side, i64),
        (text, color): (&str, Color),
        output: &mut Vec<u8>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let width = text.chars().count() as f64 * size * 0.6 + size;
        let height = size * 1.5;
        let (left, align) = match side {
            Side::Start => (x, Align::Start),
            Side::Middle => (x - width / 2.0, Align::Center),
            Side::End => (x - width, Align::End),
        };
        let mut place = area(frame, (left, y - height / 2.0), (width, height));
        place.rotation = rotation;
        let line = TextParagraph {
            runs: vec![TextRun {
                text: text.to_owned(),
                style: TextStyle {
                    // Кегль в файле бывает только целым.
                    centipoints: Some((size.round().max(1.0) as u32) * 100),
                    color: Some(color),
                    ..TextStyle::default()
                },
                ..TextRun::default()
            }],
            align: Some(align),
            bullet: Some(None),
            ..TextParagraph::default()
        };
        let levels = [LevelStyle::default()];
        let words = self.words((OTHER, ids::NUMBER_FIELD), &[line], &levels, (0, 0));
        let figure = Figure {
            rotation,
            is_text_box: true,
            body: Some(body(Anchor::Middle, [0; 4], false, Flow::Horizontal)),
            ..plain(Geometry::default(), Look::default(), false)
        };
        self.part(&figure, &place, Some(words), output);
    }
}
