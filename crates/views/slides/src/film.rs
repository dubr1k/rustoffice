//! Звук и видео на слайде показа: кадры и кнопки.

use std::collections::HashMap;

use egui::{Align2, Area, Frame, Order, Rect, Slider, TextureHandle, Ui, vec2};
use ro_i18n::Language;
use ro_motion::Act;
use ro_scene::place;
use ro_slides::{Shape, ShapeId, Slide, SlideId};
use ro_view_kit::{Icon, icon_button};

use crate::paint::to_screen;
use crate::pose::Pose;
use crate::presenter::spoken;

/// Кадр видео в памяти видеокарты.
#[derive(Clone, PartialEq)]
pub struct Still(pub TextureHandle);

impl std::fmt::Debug for Still {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(output, "Still({:?})", self.0.id())
    }
}

/// Запись, которую окно уже открыло.
#[derive(Debug, Clone, Default)]
pub struct Film {
    /// Последний кадр видео.
    pub still: Option<Still>,
    pub is_running: bool,
    /// Пройденное время и длительность в миллисекундах.
    pub position: f64,
    pub duration: Option<f64>,
}

/// Открытые записи по слайду и фигуре.
pub type Films = HashMap<(SlideId, ShapeId), Film>;

/// Вид фигуры вместе с кадром её записи. Значок голоса и запись, которая
/// скрыта до запуска, не видны.
pub(crate) fn posed(
    shape: &Shape,
    film: Option<&Film>,
    pose: &dyn Fn(&Shape) -> Option<Pose>,
) -> Option<Pose> {
    let is_running = film.is_some_and(|film| film.is_running);
    let track = shape.track.as_ref();
    let is_hidden = track.is_some_and(|own| own.is_narration || own.playback.hides && !is_running);
    if is_hidden {
        return None;
    }
    let mut own = pose(shape)?;
    own.film = film.and_then(|film| film.still.clone());
    Some(own)
}

/// Кнопки записи, над которой стоит указатель.
pub(crate) fn remote(
    ui: &Ui,
    language: Language,
    slide: &Slide,
    films: &Films,
    (page, scale): (Rect, f32),
) -> Option<(ShapeId, Act)> {
    let point = ui.ctx().pointer_latest_pos()?;
    let placed = place(&slide.shapes);
    let (shape, rect, film) = placed.iter().rev().find_map(|own| {
        let film = films.get(&(slide.id, own.shape.id))?;
        if own.shape.is_narration() {
            return None;
        }
        let rect = to_screen(page.min, scale, &own.rect);
        // Кнопки стоят под записью и вместе с ней отвечают на указатель.
        let reach = rect
            .with_max_y(rect.bottom() + 56.0)
            .expand2(vec2(8.0, 0.0));
        reach.contains(point).then_some((own.shape.id, rect, film))
    })?;
    let mut order = None;
    let area = Area::new(ui.scope_id().with(("film", shape.0)))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_TOP)
        .fixed_pos(rect.left_bottom() + vec2(0.0, 4.0))
        .constrain_to(page);
    area.show(ui.ctx(), |ui| {
        Frame::popup(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (icon, title) = match film.is_running {
                    true => (Icon::Stop, language.pick("Пауза", "Pause")),
                    false => (Icon::Play, language.pick("Играть", "Play")),
                };
                if icon_button(ui, icon, title, true).clicked() {
                    order = Some(Act::Toggle);
                }
                let Some(whole) = film.duration else {
                    ui.label(spoken(film.position));
                    return;
                };
                let mut position = film.position.min(whole);
                let slider = Slider::new(&mut position, 0.0..=whole).show_value(false);
                let slider = ui.add(slider);
                let name = language.pick("Место записи", "Position");
                let slider = slider.on_hover_text(name);
                if slider.changed() {
                    order = Some(Act::Play(position as u32));
                }
                let (passed, whole) = (spoken(position), spoken(whole));
                ui.label(format!("{passed} / {whole}"));
            });
        });
    });
    order.map(|act| (shape, act))
}
