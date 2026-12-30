//! Декор образца и миниатюры используют одни координаты на холсте 960 × 540.
//! Все цвета связаны с темой. На слайде нельзя случайно сдвинуть декор.
use crate::build::apply;
use ro_commands::Edit;
use ro_documents::{OpenDocument, OpenOptions};

pub struct Design {
    pub theme: &'static str,
    pub marks: &'static [Mark],
}

pub struct Mark {
    pub rect: [f64; 4],
    pub circle: bool,
    pub ink: &'static str,
}

const fn bar(x: f64, y: f64, w: f64, h: f64, ink: &'static str) -> Mark {
    Mark {
        rect: [x, y, w, h],
        circle: false,
        ink,
    }
}
const fn dot(x: f64, y: f64, d: f64, ink: &'static str) -> Mark {
    Mark {
        rect: [x, y, d, d],
        circle: true,
        ink,
    }
}
const STUDIO: &[Mark] = &[
    bar(0., 0., 18., 540., "accent1"),
    bar(0., 360., 18., 180., "accent2"),
    bar(0., 465., 18., 75., "accent3"),
    bar(830., 0., 130., 14., "accent4"),
    bar(874., 14., 86., 14., "accent1"),
    bar(916., 28., 44., 14., "accent2"),
];
const ORBIT: &[Mark] = &[
    dot(859., 12., 84., "accent1"),
    dot(865., 18., 72., "bg1"),
    dot(896., 36., 26., "accent2"),
    dot(869., 79., 12., "accent4"),
    dot(27., 498., 16., "accent2"),
    bar(52., 505., 190., 2., "accent1"),
];
const ATLAS: &[Mark] = &[
    bar(0., 0., 960., 9., "accent1"),
    bar(0., 0., 260., 9., "accent2"),
    bar(884., 454., 16., 86., "accent3"),
    bar(908., 422., 16., 118., "accent1"),
    bar(932., 388., 16., 152., "accent2"),
    bar(0., 531., 390., 9., "accent1"),
];
const EDITION: &[Mark] = &[
    bar(32., 29., 896., 2., "accent1"),
    bar(32., 509., 896., 2., "accent1"),
    bar(32., 29., 3., 46., "accent1"),
    bar(925., 465., 3., 46., "accent1"),
    bar(460., 22., 40., 16., "bg1"),
    dot(474., 24., 12., "accent2"),
];
pub fn design(id: &str) -> Option<Design> {
    let (theme, marks) = match id {
        "slides/studio" => ("sunset", STUDIO),
        "slides/orbit" => ("night", ORBIT),
        "slides/atlas" => ("forest", ATLAS),
        "slides/edition" => ("paper", EDITION),
        _ => return None,
    };
    Some(Design { theme, marks })
}

impl Design {
    pub(crate) fn apply(
        &self,
        doc: &mut OpenDocument,
        options: &OpenOptions,
    ) -> Result<(), String> {
        let OpenDocument::Slides(own) = &*doc else {
            return Err("Slides".into());
        };
        let size = own.session.model();
        let (w, h) = (
            size.width as f64 / ro_slides::EMU_PER_POINT as f64,
            size.height as f64 / ro_slides::EMU_PER_POINT as f64,
        );
        let at = "master1".to_owned();
        let shapes: Vec<_> = self
            .marks
            .iter()
            .map(|m| {
                let [x, y, a, b] = m.rect;
                Edit::AddShape {
                    at: at.clone(),
                    shape: if m.circle { "ellipse" } else { "rect" }.into(),
                    text: String::new(),
                    rect: [x * w / 960., y * h / 540., a * w / 960., b * h / 540.],
                }
            })
            .collect();
        let added = apply(doc, &shapes, options)?;
        if added.len() != self.marks.len() {
            return Err("Slides · master1".into());
        }
        let mut edits = vec![Edit::SetBackground {
            at,
            fill: "bg1".into(),
        }];
        for (shape, m) in added.into_iter().zip(self.marks) {
            edits.push(Edit::SetLook {
                at: shape.at,
                shape: None,
                fill: Some(m.ink.into()),
                line: Some("none".into()),
                width: None,
                dash: None,
                shadow: Some(false),
            });
        }
        apply(doc, &edits, options)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_design_survives_pptx_and_follows_the_master() {
        let mut count = 0;
        for template in crate::all() {
            let Some(appearance) = design(template.id) else {
                continue;
            };
            let OpenDocument::Slides(own) = template.build(&OpenOptions::default()).unwrap() else {
                panic!()
            };
            let deck = own.session.model();
            let themes = ro_slides::themes();
            let (_, _, theme) = themes.iter().find(|t| t.0 == appearance.theme).unwrap();
            assert_eq!(deck.slides.len(), 4);
            for slide in &deck.slides {
                assert_eq!(deck.theme(slide).colors, theme.colors);
                assert_eq!(
                    deck.backdrop(slide).count(),
                    appearance.marks.len(),
                    "{}",
                    template.id
                );
                assert_eq!(deck.background(slide).unwrap().tone(theme), theme.colors[1]);
            }
            count += 1;
        }
        assert_eq!(count, 4);
    }
}
