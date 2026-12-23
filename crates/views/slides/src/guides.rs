//! Временные отметки при переносе. Геометрию снимем один раз в начале жеста.
use crate::view::Place;
use egui::{Align2, FontId, Stroke, Ui, pos2, vec2};
use ro_scene::{Guide, Rect, Snap, snap};
use ro_slides::{EMU_PER_POINT, Frame, ShapeId, Slide};
use ro_view_kit::Kit;

pub(crate) struct Targets {
    moving: Rect,
    others: Vec<Rect>,
}

impl Targets {
    pub fn new(slide: &Slide, primary: ShapeId, frame: Frame, selected: &[ShapeId]) -> Self {
        let mut edges = frame.covered();
        let mut others = Vec::with_capacity(slide.shapes.len());
        let area = |[x, y, r, b]: [i64; 4]| Rect::of(&Frame::new(x, y, r - x, b - y));
        let members: std::collections::HashSet<_> = selected.iter().copied().collect();
        for shape in &slide.shapes {
            if shape.id == primary {
                continue;
            }
            let bounds = shape.frame.covered();
            if members.contains(&shape.id) {
                for i in 0..2 {
                    edges[i] = edges[i].min(bounds[i]);
                    edges[i + 2] = edges[i + 2].max(bounds[i + 2]);
                }
            } else {
                others.push(area(bounds));
            }
        }
        Self {
            moving: area(edges),
            others,
        }
    }

    pub fn adjust(
        &self,
        delta: (i64, i64),
        page: (f64, f64),
        reach: f64,
        lock: Option<bool>,
    ) -> Snap {
        let mut moving = self.moving;
        moving.x += delta.0 as f64 / EMU_PER_POINT as f64;
        moving.y += delta.1 as f64 / EMU_PER_POINT as f64;
        let mut found = snap(&moving, &self.others, page, reach);
        if let Some(vertical) = lock {
            if vertical {
                found.dx = 0.;
            } else {
                found.dy = 0.;
            }
            found.guides.retain(|guide| match guide {
                Guide::Vertical(_) => !vertical,
                Guide::Horizontal(_) => vertical,
                Guide::Spacing { vertical: axis, .. } => *axis == vertical,
            });
        }
        found
    }
}

pub(crate) fn paint(ui: &Ui, kit: &Kit, place: Place, page: (f32, f32), guides: &[Guide]) {
    let stroke = Stroke::new(1.5, kit.colors.focus);
    let point = |x: f64, y: f64| place.origin + vec2(x as f32, y as f32) * place.scale;
    let clip = ui.clip_rect();
    let far = place.origin + vec2(page.0, page.1) * place.scale;
    let margin = 12.;
    for &guide in guides {
        let ends = match guide {
            Guide::Vertical(x) => {
                let x = point(x, 0.).x;
                [
                    pos2(x, (place.origin.y - margin).max(clip.top())),
                    pos2(x, (far.y + margin).min(clip.bottom())),
                ]
            }
            Guide::Horizontal(y) => {
                let y = point(0., y).y;
                [
                    pos2((place.origin.x - margin).max(clip.left()), y),
                    pos2((far.x + margin).min(clip.right()), y),
                ]
            }
            Guide::Spacing {
                vertical,
                across,
                gaps,
            } => {
                let at = |n| {
                    if vertical {
                        point(across, n)
                    } else {
                        point(n, across)
                    }
                };
                let tick = if vertical { vec2(5., 0.) } else { vec2(0., 5.) };
                for (start, end) in gaps {
                    let (a, b) = (at(start), at(end));
                    ui.painter().line_segment([a, b], stroke);
                    for p in [a, b] {
                        ui.painter().line_segment([p - tick, p + tick], stroke);
                    }
                    let cm = (end - start) * 2.54 / 72.;
                    let label = kit.language.pick("см", "cm");
                    let mut text = format!("{cm:.2} {label}");
                    if kit.language == ro_i18n::Language::Russian {
                        text = text.replace('.', ",");
                    }
                    let font = FontId::proportional(12.);
                    let center = a.lerp(b, 0.5)
                        + if vertical {
                            vec2(36., 0.)
                        } else {
                            vec2(0., -15.)
                        };
                    let galley = ui.painter().layout_no_wrap(text, font, kit.colors.text);
                    if !vertical && (b.x - a.x) < galley.size().x + 8. {
                        continue;
                    }
                    let rect = Align2::CENTER_CENTER.anchor_size(center, galley.size());
                    ui.painter()
                        .rect_filled(rect.expand2(vec2(4., 2.)), 4., kit.colors.panel);
                    ui.painter().galley(rect.min, galley, kit.colors.text);
                }
                continue;
            }
        };
        ui.painter()
            .extend(egui::Shape::dashed_line(&ends, stroke, 6., 3.));
    }
}
