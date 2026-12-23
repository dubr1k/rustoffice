//! Слайды для экспорта и печати: без подсказок правки, анимации и пометок.

use egui::{Pos2, Rect, Ui};
use ro_scene::place;
use ro_slides::{Link, Presentation, Slide};
use ro_view_kit::{Kit, Pictures, Vectors};

use crate::paint::{Artist, slide_points, to_screen};
use crate::show::text_link;

/// Готовые изображения и фигуры общие для всех слайдов.
#[derive(Default)]
pub struct SlidePages {
    pictures: Pictures,
    vectors: Vectors,
}

impl SlidePages {
    /// Размер слайда в пунктах.
    pub fn size(deck: &Presentation) -> (f32, f32) {
        slide_points(deck)
    }

    /// Рисует слайд с угла `origin`. `scale` — точек в пункте.
    pub fn draw<'a>(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        (deck, slide): (&Presentation, &Slide),
        (origin, scale): (Pos2, f32),
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) {
        kit.fonts.update(ui.ctx());
        Artist {
            ctx: ui.ctx(),
            painter: ui.painter().clone(),
            fonts: &mut kit.fonts,
            pictures: &mut self.pictures,
            vectors: &mut self.vectors,
            resource,
            deck,
            language: kit.language,
            origin,
            scale,
            is_editing: false,
            proof: None,
            flat: None,
            pose: None,
            opacity: 1.0,
            paper: 1.0,
        }
        .slide(deck, slide);
    }

    /// Фигуры с переходом, нижние первыми.
    pub fn links(slide: &Slide) -> Vec<(Rect, Link)> {
        let placed = place(&slide.shapes).into_iter();
        placed
            .filter_map(|own| {
                let link = own.shape.link.clone().or_else(|| text_link(own.shape))?;
                Some((to_screen(Pos2::ZERO, 1.0, &own.rect), link))
            })
            .collect()
    }
}
