//! Настройка показа и произвольные показы.

use egui::{CollapsingHeader, RichText, Ui};
use ro_i18n::{Language, Phrase, tr};
use ro_shell::Command;
use ro_shell::actions::{ShowAction, SlideAction};
use ro_slides::{CustomShow, Presentation, ShowOptions, Slide, SlideId};
use ro_view_kit::{Icon, icon_button};

use super::ask;
use crate::request::Request;

const TITLE: Phrase = Phrase::new("Показ", "Slide show");

#[derive(Default)]
pub struct Shows {
    /// Название нового показа.
    name: String,
    /// Раздел открыла команда.
    is_called: bool,
}

impl Shows {
    pub fn open(&mut self) {
        self.is_called = true;
    }

    /// Просит ли команда показать раздел.
    pub(super) fn is_called(&self) -> bool {
        self.is_called
    }
}

/// `chosen` — слайды, выбранные в ленте.
pub(super) fn show(
    ui: &mut Ui,
    language: Language,
    deck: &Presentation,
    chosen: &[SlideId],
    panel: &mut Shows,
    output: &mut Vec<Request>,
) {
    let is_called = std::mem::take(&mut panel.is_called);
    let header = CollapsingHeader::new(TITLE.get(language))
        .id_salt("slide shows")
        .open(is_called.then_some(true));
    let header = header.show(ui, |ui| {
        options(ui, language, deck, output);
        ui.add_space(6.0);
        ui.label(RichText::new(language.pick("Произвольные показы", "Custom shows")).strong());
        for show in deck.custom_shows.iter() {
            ui.push_id(("custom show", show.id), |ui| {
                custom(ui, language, deck, show, chosen, output);
            });
        }
        create(ui, language, chosen, &mut panel.name, output);
    });
    if is_called {
        header.header_response.scroll_to_me(None);
        header.header_response.request_focus();
    }
}

fn run(output: &mut Vec<Request>, action: ShowAction) {
    ask(output, SlideAction::Show(action));
}

fn options(ui: &mut Ui, language: Language, deck: &Presentation, output: &mut Vec<Request>) {
    let mut own = deck.show_options;
    let title = language.pick("По кругу до нажатия Esc", "Loop until Esc");
    let mut is_changed = ui.checkbox(&mut own.loops, title).changed();
    let title = language.pick("Сменять слайды по их времени", "Use slide timings");
    is_changed |= ui.checkbox(&mut own.uses_timings, title).changed();
    let title = language.pick("Закадровый голос", "Play narrations");
    is_changed |= ui.checkbox(&mut own.plays_voice, title).changed();
    ui.horizontal_wrapped(|ui| {
        let title = language.pick("Репетиция с таймером", "Rehearse timings");
        if ui.button(title).clicked() {
            output.push(Command::Rehearse.into());
        }
        let has_timings = |slide: &Slide| {
            let own = slide.transition.as_ref();
            own.is_some_and(|own| own.after.is_some())
        };
        let title = language.pick("Убрать время слайдов", "Clear slide timings");
        let is_timed = deck.slides.iter().any(has_timings);
        if ui.add_enabled(is_timed, egui::Button::new(title)).clicked() {
            run(output, ShowAction::ClearTimings);
        }
        let title = language.pick("Записать с голосом…", "Record with voice…");
        if ui.button(title).clicked() {
            output.push(Command::RecordShow.into());
        }
        let title = language.pick("Убрать голос", "Clear narrations");
        let has_voice = deck.slides.iter().any(Slide::has_voice);
        if ui
            .add_enabled(has_voice, egui::Button::new(title))
            .clicked()
        {
            run(output, ShowAction::ClearVoices);
        }
    });
    let current = own.custom.and_then(|id| deck.custom_show(id));
    let all = language.pick("Все слайды", "All slides");
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(language.pick("Показывать", "Show"));
        let list = egui::ComboBox::from_id_salt("shown slides")
            .width(150.0)
            .truncate()
            .selected_text(current.map_or(all, |show| &show.name));
        let list = list.show_ui(ui, |ui| {
            is_changed |= ui.selectable_value(&mut own.custom, None, all).changed();
            for show in deck.custom_shows.iter() {
                let item = ui.selectable_value(&mut own.custom, Some(show.id), &show.name);
                is_changed |= item.changed();
            }
        });
        list.response.labelled_by(label.id);
    });
    if is_changed {
        let own = ShowOptions {
            custom: own.custom.filter(|id| deck.custom_show(*id).is_some()),
            ..own
        };
        run(output, ShowAction::Options(own));
    }
}

fn custom(
    ui: &mut Ui,
    language: Language,
    deck: &Presentation,
    show: &CustomShow,
    chosen: &[SlideId],
    output: &mut Vec<Request>,
) {
    ui.horizontal(|ui| {
        name(ui, language, show, output);
        let title = language.pick("Начать этот показ", "Start this show");
        if icon_button(ui, Icon::Play, title, !show.slides.is_empty()).clicked() {
            output.push(Request::StartShow(show.id));
        }
        let title = language.pick(
            "Удалить показ, слайды останутся",
            "Delete the show, keep the slides",
        );
        if icon_button(ui, Icon::Close, title, true).clicked() {
            run(output, ShowAction::Remove(show.id));
        }
    });
    let count = show.slides.len();
    let title = tr!(language, "Слайдов: {count}", "Slides: {count}");
    CollapsingHeader::new(title)
        .id_salt("custom show slides")
        .show(ui, |ui| {
            for (at, id) in show.slides.iter().enumerate() {
                if let Some(slides) = line(ui, language, deck, (show, at), *id, output) {
                    run(output, ShowAction::Slides(show.id, slides));
                }
            }
            let title = language.pick("Добавить выбранные слайды", "Add the selected slides");
            let button = egui::Button::new(title);
            if ui.add_enabled(!chosen.is_empty(), button).clicked() {
                let slides = [show.slides.as_slice(), chosen].concat();
                run(output, ShowAction::Slides(show.id, slides));
            }
        });
}

/// Слайд показа. Возвращает новый состав, если его поменяли.
fn line(
    ui: &mut Ui,
    language: Language,
    deck: &Presentation,
    (show, at): (&CustomShow, usize),
    id: SlideId,
    output: &mut Vec<Request>,
) -> Option<Vec<SlideId>> {
    let index = deck.index_of(id).ok()?;
    let slide = deck.slides.get(index)?;
    let mut changed = None;
    ui.push_id(at, |ui| {
        ui.horizontal(|ui| {
            let last = show.slides.len() - 1;
            let title = language.pick("Раньше", "Move up");
            if icon_button(ui, Icon::ChevronUp, title, at > 0).clicked() {
                let mut slides = show.slides.clone();
                slides.swap(at, at - 1);
                changed = Some(slides);
            }
            let title = language.pick("Позже", "Move down");
            if icon_button(ui, Icon::ChevronDown, title, at < last).clicked() {
                let mut slides = show.slides.clone();
                slides.swap(at, at + 1);
                changed = Some(slides);
            }
            // Показ без слайдов не бывает: последний уходит вместе с показом.
            let title = language.pick("Убрать из показа", "Remove from the show");
            if icon_button(ui, Icon::Close, title, last > 0).clicked() {
                let mut slides = show.slides.clone();
                slides.remove(at);
                changed = Some(slides);
            }
            let text = format!("{}. {}", index + 1, slide.title());
            let text = match slide.hidden {
                true => RichText::new(text).weak(),
                false => RichText::new(text),
            };
            let button = egui::Button::selectable(false, text).truncate();
            if ui.add(button).clicked() {
                output.push(Request::ShowSlide(id));
            }
        });
    });
    changed
}

/// Название показа. Пустое не принимается.
fn name(ui: &mut Ui, language: Language, show: &CustomShow, output: &mut Vec<Request>) {
    let id = ui.scope_id().with("show name");
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| show.name.clone());
    // Две кнопки icon_button по 28 пт и промежутки перед ними.
    let available = ui.available_width() - 2. * (28. + ui.spacing().item_spacing.x);
    let field = ro_view_kit::singleline(&mut text)
        .id(id.with("field"))
        .desired_width(available.clamp(24., 150.));
    let field = ui.add(field);
    field.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, &text, &text, "");
        info.label = Some(language.pick("Название показа", "Show name").to_owned());
        info
    });
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
        return;
    }
    ui.data_mut(|data| data.remove::<String>(id));
    if field.lost_focus() && !text.trim().is_empty() && text != show.name {
        let action = SlideAction::Show(ShowAction::Rename(show.id, text));
        output.push(Request::Commit(action.into()));
    }
}

fn create(
    ui: &mut Ui,
    language: Language,
    chosen: &[SlideId],
    name: &mut String,
    output: &mut Vec<Request>,
) {
    let label = ui.label(language.pick(
        "Новый показ из выбранных слайдов",
        "New show from the selected slides",
    ));
    ui.horizontal_wrapped(|ui| {
        let hint = language.pick("Название", "Name");
        let field = ro_view_kit::singleline(name)
            .hint_text(hint)
            .desired_width(150.0);
        let field = ui.add(field).labelled_by(label.id);
        let is_ready = !name.trim().is_empty() && !chosen.is_empty();
        let button = egui::Button::new(language.pick("Создать", "Create"));
        let is_entered =
            field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if ui.add_enabled(is_ready, button).clicked() || is_ready && is_entered {
            let name = std::mem::take(name);
            run(output, ShowAction::Add(name, chosen.to_vec()));
        }
    });
}

#[test]
fn narrow_custom_show_keeps_both_buttons_inside_the_panel() {
    let deck = Presentation::default();
    let show = CustomShow {
        id: 1,
        name: "Длинное название произвольного показа".repeat(4),
        slides: vec![SlideId(1)],
    };
    for language in Language::ALL {
        let mut stage = ro_stage::Stage::new(300., 400.);
        stage.frame(Vec::new(), |ui| {
            // Узкий инспектор после отступов, вложения и полосы прокрутки.
            ui.set_width(206.);
            let right = ui.max_rect().right();
            custom(ui, language, &deck, &show, &[], &mut Vec::new());
            assert!(ui.min_rect().right() <= right + 0.5);
        });
    }
}
