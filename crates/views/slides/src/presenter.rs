//! Экран докладчика: текущий слайд, следующий шаг, заметки и время.

use egui::{
    Align, Button, Layout as Flow, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, vec2,
};
use ro_i18n::{Language, tr};
use ro_motion::{Moved, settled};
use ro_slides::Presentation;
use ro_view_kit::{Icon, Kit, icon_button};

use crate::show::{Curtain, ShowEvent, SlideShow, Stage};
use crate::view::SlidesView;

/// Кегль заметок, который меняет докладчик.
const SIZES: std::ops::RangeInclusive<f32> = 12.0..=48.0;
/// Высота ленты слайдов.
const STRIP: f32 = 92.0;

/// Время доклада. Его можно остановить и начать заново.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Clock {
    /// Когда пошёл отсчёт. `None` — пауза.
    since: Option<f64>,
    /// Сколько прошло до последней остановки.
    passed: f64,
    /// Кегль заметок.
    pub notes: f32,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            since: None,
            passed: 0.0,
            notes: 18.0,
        }
    }
}

impl Clock {
    pub fn start(&mut self, now: f64) {
        self.since.get_or_insert(now);
    }

    fn toggle(&mut self, now: f64) {
        match self.since.take() {
            Some(since) => self.passed += now - since,
            None => self.since = Some(now),
        }
    }

    fn reset(&mut self, now: f64) {
        self.passed = 0.0;
        self.since = self.since.map(|_| now);
    }

    fn text(&self, now: f64) -> String {
        let passed = self.passed + self.since.map_or(0.0, |since| now - since);
        spoken(passed)
    }
}

/// Прошедшее время, заданное в миллисекундах.
pub fn spoken(passed: f64) -> String {
    let seconds = (passed / 1000.0).max(0.0) as u64;
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    let seconds = seconds % 60;
    match hours {
        0 => format!("{minutes:02}:{seconds:02}"),
        hours => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// Что докладчик сделал на своём экране.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    Back,
    Forward,
    Black,
    Pause,
    Reset,
    Smaller,
    Larger,
    Jump(usize),
    Screen,
    End,
}

// Три кнопки в первом ряду и две во втором на узком экране. Размеры
// задаём до рисования слайда, иначе второй ряд закроет нижний край слайда.
fn control_rects(free: Rect, gap: egui::Vec2) -> [Rect; 5] {
    let count = if free.width() >= 5. * 108. + 4. * gap.x {
        5
    } else {
        3
    };
    let height = 32.;
    let rows = 5_usize.div_ceil(count);
    let stride = height + gap.y;
    let top = free.bottom() - height - (rows - 1) as f32 * stride;
    std::array::from_fn(|i| {
        let row = i / count;
        let columns = (5 - row * count).min(count);
        let width =
            ((free.width() - gap.x * (columns - 1) as f32) / columns as f32).clamp(0., 128.);
        let left = free.left() + (i % count) as f32 * (width + gap.x);
        Rect::from_min_size(
            egui::pos2(left, top + row as f32 * stride),
            vec2(width, height),
        )
    })
}

impl SlideShow {
    /// Рисует экран докладчика. `time` — местное время строкой, `now` — общее
    /// для обоих экранов время показа в миллисекундах.
    #[expect(clippy::too_many_arguments, reason = "экран целиком")]
    pub fn console<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        view: &mut SlidesView,
        model: &Presentation,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
        time: &str,
        now: f64,
    ) -> ShowEvent {
        self.is_presented = true;
        self.ready(model, now);
        let language = kit.language;
        let whole = ui.max_rect().shrink(12.0);
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, kit.colors.panel);
        let strip_top = whole.bottom() - STRIP;
        let wide = (whole.width() * 0.62).round();
        let main = Rect::from_min_max(whole.min, egui::pos2(whole.left() + wide, strip_top - 8.0));
        let side = Rect::from_min_max(
            egui::pos2(main.right() + 16.0, whole.top()),
            egui::pos2(whole.right(), strip_top - 8.0),
        );
        let strip = Rect::from_min_max(egui::pos2(whole.left(), strip_top), whole.max);
        let mut press = None;
        // Секунды идут, даже когда на слайде ничего не меняется.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));

        let mut area = ui.new_child(UiBuilder::new().max_rect(main));
        area.shrink_clip_rect(main);
        press = press.or(self.head(&mut area, kit, model, time, now));
        let free = area.available_rect_before_wrap().intersect(main);
        let buttons = control_rects(free, area.spacing().item_spacing);
        let room = free.with_max_y((buttons[0].top() - 8.).max(free.top()));
        self.live(&area, kit, view, model, resource, room, now);
        self.remote(&area, model, kit, crate::show::fitted(model, room));
        press = press.or(self.tools(&mut area, language, buttons));

        let mut area = ui.new_child(UiBuilder::new().max_rect(side));
        area.shrink_clip_rect(side);
        press = press.or(self.aside(&mut area, kit, view, model, resource, now));
        let mut area = ui.new_child(UiBuilder::new().max_rect(strip));
        area.shrink_clip_rect(strip);
        press = press.or(self.all(&mut area, kit, view, model, resource));

        if let Some(event) = self.keys(ui, model, now) {
            return event;
        }
        match press {
            Some(press) => self.act(press, model, now),
            None => self.question(ui, kit, whole),
        }
    }

    fn act(&mut self, press: Press, model: &Presentation, now: f64) -> ShowEvent {
        match press {
            Press::Back => self.backward(model, now),
            Press::Forward => {
                if !self.forward(model, now) {
                    return ShowEvent::Finished;
                }
            }
            Press::Black => self.cover(Curtain::Black),
            Press::Pause => self.clock.toggle(now),
            Press::Reset => self.clock.reset(now),
            Press::Smaller => self.clock.notes = (self.clock.notes - 2.0).max(*SIZES.start()),
            Press::Larger => self.clock.notes = (self.clock.notes + 2.0).min(*SIZES.end()),
            Press::Jump(place) => self.turn(model, now, |show| show.to_place(model, place)),
            Press::Screen => return ShowEvent::NextScreen,
            Press::End => return ShowEvent::Finished,
        }
        ShowEvent::Running
    }

    /// Время доклада, номер слайда и часы.
    fn head(
        &self,
        ui: &mut Ui,
        kit: &Kit,
        model: &Presentation,
        time: &str,
        now: f64,
    ) -> Option<Press> {
        let language = kit.language;
        let mut press = None;
        ui.horizontal(|ui| {
            let passed = self.clock.text(now);
            let shown = ui.label(RichText::new(&passed).size(28.0).strong());
            shown.widget_info(|| {
                let text = tr!(language, "Прошло {passed}", "Elapsed {passed}");
                egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, text)
            });
            let is_running = self.clock.since.is_some();
            let (icon, title) = match is_running {
                true => (
                    Icon::Stop,
                    language.pick("Остановить время", "Pause the timer"),
                ),
                false => (
                    Icon::Play,
                    language.pick("Продолжить время", "Resume the timer"),
                ),
            };
            if icon_button(ui, icon, title, true).clicked() {
                press = Some(Press::Pause);
            }
            let title = language.pick("Начать отсчёт заново", "Reset the timer");
            if icon_button(ui, Icon::Undo, title, true).clicked() {
                press = Some(Press::Reset);
            }
            ui.with_layout(Flow::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(time).size(20.0));
                ui.add_space(12.0);
                let show = self.current();
                let (number, count) = (show.place() + 1, show.stops(model).len());
                let text = tr!(
                    language,
                    "Слайд {number} из {count}",
                    "Slide {number} of {count}"
                );
                let caption = RichText::new(&text).size(16.0).color(kit.colors.weak);
                ui.add(egui::Label::new(caption).truncate())
                    .on_hover_text(text);
            });
        });
        ui.add_space(6.0);
        press
    }

    /// То же, что видят слушатели.
    #[expect(clippy::too_many_arguments, reason = "слайд целиком")]
    fn live<'a>(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        view: &mut SlidesView,
        model: &Presentation,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
        room: Rect,
        now: f64,
    ) {
        let page = crate::show::fitted(model, room);
        let line = Stroke::new(1.0, kit.colors.border);
        self.draw(ui, kit, view, model, resource, page, now);
        ui.painter()
            .rect_stroke(page, 0.0, line, StrokeKind::Outside);
    }

    fn tools(&self, ui: &mut Ui, language: Language, places: [Rect; 5]) -> Option<Press> {
        let mut press = None;
        let commands = [
            (language.pick("Назад", "Back"), Press::Back),
            (language.pick("Дальше", "Next"), Press::Forward),
            (language.pick("Закрыть экран", "Black screen"), Press::Black),
            (language.pick("Другой экран", "Other screen"), Press::Screen),
            (language.pick("Закончить", "End show"), Press::End),
        ];
        for (place, (text, action)) in places.into_iter().zip(commands) {
            let on = self.curtain == Curtain::Black && action == Press::Black;
            let button = Button::new(text).truncate().selected(on);
            if ui.place(place, button).on_hover_text(text).clicked() {
                press = Some(action);
            }
        }
        press
    }

    /// Следующий шаг и заметки.
    fn aside<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        view: &mut SlidesView,
        model: &Presentation,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
        now: f64,
    ) -> Option<Press> {
        let language = kit.language;
        let mut press = None;
        ui.label(RichText::new(language.pick("Следующий шаг", "Up next")).strong());
        let free = ui.available_rect_before_wrap();
        let high = (free.width() * 0.5625).min(free.height() * 0.45);
        let (room, _) = ui.allocate_exact_size(vec2(free.width(), high), Sense::hover());
        match self.next(model, now) {
            Some((index, looks)) => {
                let page = crate::show::fitted(model, room);
                let slide = &model.slides[index];
                let mut stage = Stage {
                    ui,
                    kit: &mut *kit,
                    view,
                    model,
                    resource,
                    page,
                    has_paper: true,
                    films: None,
                };
                stage.slide(slide, &looks, &ro_motion::Layer::default());
                let line = Stroke::new(1.0, kit.colors.border);
                ui.painter()
                    .rect_stroke(page, 0.0, line, StrokeKind::Outside);
            }
            None => {
                let text = language.pick("Конец показа", "End of show");
                let font = egui::FontId::proportional(16.0);
                let align = egui::Align2::CENTER_CENTER;
                ui.painter()
                    .text(room.center(), align, text, font, kit.colors.weak);
            }
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(language.pick("Заметки", "Notes")).strong());
            ui.with_layout(Flow::right_to_left(Align::Center), |ui| {
                let title = language.pick("Крупнее", "Larger");
                if icon_button(ui, Icon::Plus, title, true).clicked() {
                    press = Some(Press::Larger);
                }
                let title = language.pick("Мельче", "Smaller");
                if icon_button(ui, Icon::Minus, title, true).clicked() {
                    press = Some(Press::Smaller);
                }
            });
        });
        let slide = model.slides.get(self.index());
        let notes = slide.map_or("", |slide| slide.notes.trim());
        let list = ScrollArea::vertical()
            .id_salt(("presenter notes", self.index()))
            .auto_shrink(false);
        list.show(ui, |ui| {
            let text = match notes.is_empty() {
                true => RichText::new(language.pick("Заметок нет", "No notes")).weak(),
                false => RichText::new(notes),
            };
            let text = text.size(self.clock.notes);
            ui.add(egui::Label::new(text).wrap());
        });
        press
    }

    /// Лента слайдов показа: щелчок переводит показ на выбранный.
    fn all<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        view: &mut SlidesView,
        model: &Presentation,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) -> Option<Press> {
        let mut press = None;
        let page = crate::show::fitted(
            model,
            Rect::from_min_size(ui.max_rect().min, vec2(1e4, 64.0)),
        );
        let step = page.width() + 10.0;
        let stops = self.current().stops(model);
        let current = self.current().place();
        let is_new = self.seen.replace(current) != Some(current);
        let list = ScrollArea::horizontal()
            .id_salt("presenter strip")
            .auto_shrink(false);
        list.show_viewport(ui, |ui, visible| {
            ui.set_min_size(vec2(step * stops.len() as f32, 64.0 + 18.0));
            let corner = ui.min_rect().min + vec2(2.0, 2.0);
            for (index, stop) in stops.iter().enumerate() {
                let slide = &model.slides[*stop];
                let place =
                    Rect::from_min_size(corner + vec2(step * index as f32, 0.0), page.size());
                if index == current && is_new {
                    ui.scroll_to_rect(place.expand(step), None);
                }
                let shown = visible.translate(ui.min_rect().min.to_vec2());
                if !shown.intersects(place) {
                    continue;
                }
                let id = ui.scope_id().with(("presenter slide", index));
                let response = ui.interact(place, id, Sense::click());
                let language = kit.language;
                let number = index + 1;
                response.widget_info(|| {
                    let title = slide.title();
                    let text = tr!(
                        language,
                        "Слайд {number}. {title}",
                        "Slide {number}. {title}"
                    );
                    let role = egui::accesskit::Role::ListBoxOption;
                    egui::WidgetInfo::selected(role, true, index == current, text)
                });
                let looks = std::collections::HashMap::new();
                let mut stage = Stage {
                    ui,
                    kit: &mut *kit,
                    view: &mut *view,
                    model,
                    resource,
                    page: place,
                    has_paper: true,
                    films: None,
                };
                stage.slide(slide, &looks, &ro_motion::Layer::default());
                let (width, color) = match index == current {
                    true => (2.5, kit.colors.accent),
                    false => (1.0, kit.colors.border),
                };
                let line = Stroke::new(width, color);
                ui.painter()
                    .rect_stroke(place, 2.0, line, StrokeKind::Outside);
                if slide.hidden {
                    let shade = kit.colors.panel.gamma_multiply(0.6);
                    ui.painter().rect_filled(place, 0.0, shade);
                }
                if response.clicked() {
                    press = Some(Press::Jump(index));
                }
            }
        });
        press
    }

    /// Слайд и вид фигур после следующего щелчка.
    fn next(&self, model: &Presentation, now: f64) -> Option<(usize, crate::show::Looks)> {
        let mut player = self.player.clone()?;
        match player.advance(model, now) {
            Moved::End => None,
            Moved::Step => {
                let index = player.show().index();
                Some((index, player.looks(model, f64::INFINITY)))
            }
            Moved::Slide => {
                let index = player.show().index();
                // Слайд показывается заполненным: докладчик готовится к нему.
                Some((index, settled(model, index)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presenter_controls_fit_left_of_notes_and_above_the_filmstrip() {
        for width in [560_f32, 800., 960., 1280.] {
            let main = ((width - 24.) * 0.62).round();
            let free = Rect::from_min_size(egui::pos2(12., 70.), vec2(main, 206.));
            let buttons = control_rects(free, vec2(8., 6.));
            assert_eq!(buttons[0].top() < buttons[4].top(), width < 960.);
            for (i, button) in buttons.iter().enumerate() {
                assert!(free.expand(0.01).contains_rect(*button), "{button:?}");
                assert!(button.width() >= 100. && button.height() >= 32.);
                assert!(buttons[..i].iter().all(|other| !button.intersects(*other)));
            }
        }
    }

    #[test]
    fn clock_stops_continues_and_starts_again() {
        let mut clock = Clock::default();
        clock.start(1000.0);
        assert_eq!(clock.text(66_000.0), "01:05");
        clock.toggle(66_000.0);
        assert_eq!(clock.text(9e6), "01:05");
        clock.toggle(9e6);
        assert_eq!(clock.text(9e6 + 3_600_000.0), "1:01:05");
        clock.reset(1e7);
        assert_eq!(clock.text(1e7 + 2000.0), "00:02");
    }
}
