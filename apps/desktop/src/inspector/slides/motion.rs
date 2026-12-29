//! Анимация фигур и переход слайда.

use egui::{Align, ComboBox, DragValue, Layout, Popup, RichText, ScrollArea, Ui};
use ro_i18n::{Language, Phrase, tr};
use ro_shell::Action;
use ro_shell::actions::{EffectChange, SlideAction};
use ro_slides::{
    Effect, EffectClass, Gap, Lettering, Part, Selection, Slide, Start, TextUnit, Transition,
    TransitionKind, presets,
};
use ro_view_kit::{Icon, icon_button};

use super::ask;
use crate::inspector::look::label;
use crate::inspector::{grid, heading};
use crate::request::Request;
use crate::toolbar::fraction;

const CLASSES: [(EffectClass, Phrase); 4] = [
    (EffectClass::Entrance, Phrase::new("Появление", "Entrance")),
    (EffectClass::Emphasis, Phrase::new("Выделение", "Emphasis")),
    (EffectClass::Exit, Phrase::new("Исчезновение", "Exit")),
    (EffectClass::Path, Phrase::new("Движение", "Motion")),
];

const STARTS: [(Start, Phrase); 3] = [
    (Start::Click, Phrase::new("По щелчку", "On click")),
    (
        Start::With,
        Phrase::new("Вместе с предыдущим", "With previous"),
    ),
    (
        Start::After,
        Phrase::new("После предыдущего", "After previous"),
    ),
];

/// Список анимации слайда.
pub fn show(
    ui: &mut Ui,
    language: Language,
    slide: &Slide,
    selection: &Selection,
    output: &mut Vec<Request>,
) {
    add(ui, language, slide, selection, output);
    ui.add_space(4.0);
    list(ui, language, slide, output);
}

/// Кнопка нового эффекта для выделенных фигур.
fn add(
    ui: &mut Ui,
    language: Language,
    slide: &Slide,
    selection: &Selection,
    output: &mut Vec<Request>,
) {
    let shapes = selection.all();
    let lines = shapes.iter().filter_map(|id| slide.shape(*id).ok());
    let has_lines = lines
        .filter_map(|shape| shape.text.as_ref())
        .any(|text| text.iter().filter(|line| !line.is_empty()).count() > 1);
    let id = ui.scope_id().with("by paragraph");
    let mut by_paragraph = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    ui.horizontal(|ui| {
        let title = language.pick("Добавить эффект", "Add effect");
        let button = ui.add_enabled(!shapes.is_empty(), egui::Button::new(title).right_text("▾"));
        let hint = language.pick("Сначала выберите фигуру", "Select a shape first");
        let button = button.on_disabled_hover_text(hint);
        Popup::menu(&button).show(|ui| {
            for (class, name) in CLASSES {
                ui.menu_button(name.get(language), |ui| {
                    ScrollArea::vertical()
                        .max_height(420.0)
                        .min_scrolled_height(420.0)
                        .show(ui, |ui| {
                            if class == EffectClass::Path {
                                let title = language.pick("Нарисовать путь…", "Draw a path…");
                                if ui.button(title).clicked() {
                                    output.push(Request::TraceRoute(slide.id, shapes.clone()));
                                    ui.close();
                                }
                                ui.separator();
                            }
                            let own = presets().iter().filter(|preset| preset.class == class);
                            for preset in own.filter(|preset| !preset.is_custom()) {
                                if ui.button(preset.name.get(language)).clicked() {
                                    let by_paragraph = by_paragraph && has_lines;
                                    ask(output, SlideAction::AddEffect(preset, by_paragraph));
                                    ui.close();
                                }
                            }
                        });
                });
            }
        });
        let plays = !slide.effects.is_empty()
            || slide.transition.as_ref().is_some_and(|t| t.kind.is_some());
        let title = language.pick("Проверить", "Preview");
        if ui.add_enabled(plays, egui::Button::new(title)).clicked() {
            output.push(Request::PlaySlide(slide.id));
        }
    });
    if shapes.is_empty() && !slide.id.is_page() {
        let hint = language.pick(
            "Выберите фигуру на слайде, чтобы добавить эффект.",
            "Select a shape on the slide to add an effect.",
        );
        ui.label(RichText::new(hint).weak());
    }
    if has_lines {
        let title = language.pick("Абзацы по очереди", "One paragraph at a time");
        if ui.checkbox(&mut by_paragraph, title).changed() {
            ui.data_mut(|data| data.insert_temp(id, by_paragraph));
        }
    }
}

/// Эффекты слайда по порядку. Выбранный раскрывает свои настройки.
fn list(ui: &mut Ui, language: Language, slide: &Slide, output: &mut Vec<Request>) {
    let id = ui.scope_id().with(("effect", slide.id.0));
    let chosen = ui.data(|data| data.get_temp::<usize>(id));
    let mut step = 0;
    for (at, effect) in slide.effects.iter().enumerate() {
        if !slide.plays(effect) {
            continue;
        }
        let is_click = effect.start == Start::Click && effect.trigger.is_none();
        step += usize::from(is_click);
        let number = match (effect.trigger.is_some(), is_click) {
            (true, _) => "⚡".to_owned(),
            (false, true) => step.to_string(),
            (false, false) => "·".to_owned(),
        };
        let text = format!("{number}  {}", describe(slide, effect, language));
        let is_chosen = chosen == Some(at);
        let button = egui::Button::selectable(is_chosen, text).truncate();
        let across = Layout::top_down_justified(Align::Min);
        let row = ui.with_layout(across, |ui| ui.add(button)).inner;
        if row.clicked() {
            ui.data_mut(|data| match is_chosen {
                true => data.remove::<usize>(id),
                false => {
                    data.insert_temp(id, at);
                }
            });
            output.push(Request::PickShape(slide.id, effect.shape));
        }
        if is_chosen {
            settings(ui, language, slide, (at, effect), output);
        }
    }
    if slide.effects.is_empty() {
        let text = language.pick("На слайде нет анимации.", "No animation on this slide.");
        ui.label(RichText::new(text).weak());
    }
}

fn describe(slide: &Slide, effect: &Effect, language: Language) -> String {
    let shape = slide.shape(effect.shape);
    let shape = shape.map_or("", |shape| shape.name.as_str());
    let mut classes = CLASSES.iter();
    let class = classes.find(|(class, _)| *class == effect.class);
    let class = class.map_or(
        language.pick("Звук и видео", "Media"),
        |(_, name)| name.get(language),
    );
    let name = effect.preset().map_or(class, |own| own.name.get(language));
    match effect.part {
        Part::Paragraphs(from, to) if from == to => {
            let line = from + 1;
            tr!(
                language,
                "{name}: {shape}, абзац {line}",
                "{name}: {shape}, paragraph {line}"
            )
        }
        _ => format!("{name}: {shape}"),
    }
}

fn settings(
    ui: &mut Ui,
    language: Language,
    slide: &Slide,
    (at, effect): (usize, &Effect),
    output: &mut Vec<Request>,
) {
    let change = |change: EffectChange| SlideAction::ChangeEffect(at, change);
    ui.indent(("effect settings", at), |ui| {
        grid(ui, "effect", |ui| {
            label(ui, language.pick("Начало", "Start"));
            let current = STARTS.iter().find(|(start, _)| *start == effect.start);
            ComboBox::from_id_salt("effect start")
                .width(130.0)
                .selected_text(current.map_or("", |(_, name)| name.get(language)))
                .show_ui(ui, |ui| {
                    for (start, name) in STARTS {
                        let is_on = start == effect.start;
                        if ui.selectable_label(is_on, name.get(language)).clicked() {
                            ask(output, change(EffectChange::Start(start)));
                        }
                    }
                })
                .response
                .accessible_name(language.pick("Начало анимации", "Animation start"));
            ui.end_row();
            let variants = effect.preset().map_or(&[][..], |preset| preset.variants);
            if !variants.is_empty() {
                label(ui, language.pick("Вариант", "Option"));
                let mut known = variants.iter();
                let current = known.find(|(own, _)| *own == effect.variant);
                ComboBox::from_id_salt("effect variant")
                    .width(130.0)
                    .selected_text(current.map_or("", |(_, name)| name.get(language)))
                    .show_ui(ui, |ui| {
                        for (own, name) in variants {
                            let is_on = *own == effect.variant;
                            if ui.selectable_label(is_on, name.get(language)).clicked() {
                                ask(output, change(EffectChange::Variant(*own)));
                            }
                        }
                    })
                    .response
                    .accessible_name(language.pick("Вариант анимации", "Animation option"));
                ui.end_row();
            }
            let duration = effect.duration();
            if duration > 0 && duration != ro_slides::FOREVER {
                let title = language.pick("Длится, с", "Duration, s");
                label(ui, title);
                if let Some(value) = seconds(ui, language, title, duration, 0.05) {
                    let action = change(EffectChange::Duration(value));
                    output.push(Request::Commit(action.into()));
                }
                ui.end_row();
            }
            let title = language.pick("Задержка, с", "Delay, s");
            label(ui, title);
            if let Some(value) = seconds(ui, language, title, effect.delay, 0.0) {
                let action = change(EffectChange::Delay(value));
                output.push(Request::Commit(action.into()));
            }
            ui.end_row();
            letters(ui, language, slide, (at, effect), output);
            trigger(ui, language, slide, (at, effect), output);
        });
        ui.horizontal(|ui| {
            // Эффекты удалённых фигур не видны, поэтому порядок считается без них.
            let shown = |at: &usize| slide.plays(&slide.effects[*at]);
            let before = (0..at).rev().find(shown);
            let after = (at + 1..slide.effects.len()).find(shown);
            let moves = [
                (Icon::ChevronUp, before, language.pick("Раньше", "Earlier")),
                (Icon::ChevronDown, after, language.pick("Позже", "Later")),
            ];
            let id = ui.scope_id().with("moved");
            for (icon, to, title) in moves {
                if icon_button(ui, icon, title, to.is_some()).clicked()
                    && let Some(to) = to
                {
                    ask(output, SlideAction::MoveEffect(at, to));
                    ui.data_mut(|data| data.insert_temp(id, to));
                }
            }
            if ui.button(language.pick("Удалить", "Delete")).clicked() {
                ask(output, SlideAction::RemoveEffect(at));
            }
        });
    });
}

/// Показ текста по словам и по буквам.
fn letters(
    ui: &mut Ui,
    language: Language,
    slide: &Slide,
    (at, effect): (usize, &Effect),
    output: &mut Vec<Request>,
) {
    let has_text = slide.shape(effect.shape).is_ok_and(|shape| {
        let mut lines = shape.text.iter().flatten();
        lines.any(|line| !line.is_empty())
    });
    let is_fixed = effect.class == EffectClass::Media || effect.part == Part::Background;
    if !has_text || is_fixed {
        return;
    }
    let change = |letters| SlideAction::ChangeEffect(at, EffectChange::Letters(letters));
    let units = [
        (None, language.pick("Целиком", "All at once")),
        (Some(TextUnit::Word), language.pick("По словам", "By word")),
        (
            Some(TextUnit::Letter),
            language.pick("По буквам", "By letter"),
        ),
    ];
    let unit = effect.letters.map(|own| own.unit);
    label(ui, language.pick("Текст", "Text"));
    let current = units.iter().find(|(own, _)| *own == unit);
    ComboBox::from_id_salt("effect letters")
        .width(130.0)
        .selected_text(current.map_or("", |(_, name)| name))
        .show_ui(ui, |ui| {
            for (own, name) in units {
                if ui.selectable_label(own == unit, name).clicked() && own != unit {
                    let next = own.map(|unit| match effect.letters {
                        Some(known) => Lettering { unit, ..known },
                        None => Lettering::new(unit),
                    });
                    ask(output, change(next));
                }
            }
        })
        .response
        .accessible_name(language.pick("Анимация текста", "Text animation"));
    ui.end_row();
    let Some(known) = effect.letters else {
        return;
    };
    // Доля длительности показывается временем: его и меняют.
    let title = language.pick("Между частями, с", "Between parts, s");
    label(ui, title);
    let wait = known.wait(effect.duration()).round() as u32;
    if let Some(time) = seconds(ui, language, title, wait, 0.0) {
        let gap = Gap::Time(time);
        output.push(Request::Commit(
            change(Some(Lettering { gap, ..known })).into(),
        ));
    }
    ui.end_row();
    label(ui, "");
    let mut is_backward = known.is_backward;
    let title = language.pick("С конца", "From the end");
    if ui.checkbox(&mut is_backward, title).changed() {
        let next = Lettering {
            is_backward,
            ..known
        };
        ask(output, change(Some(next)));
    }
    ui.end_row();
}

/// Фигура, щелчок по которой запускает эффект.
fn trigger(
    ui: &mut Ui,
    language: Language,
    slide: &Slide,
    (at, effect): (usize, &Effect),
    output: &mut Vec<Request>,
) {
    label(ui, language.pick("Щелчок по", "Click on"));
    let common = language.pick("Любому месту", "Anywhere");
    let shape = effect.trigger.and_then(|id| slide.shape(id).ok());
    ComboBox::from_id_salt("effect trigger")
        .width(130.0)
        .height(320.0)
        .truncate()
        .selected_text(shape.map_or(common, |shape| shape.name.as_str()))
        .show_ui(ui, |ui| {
            let mut choice = |ui: &mut Ui, trigger, name: &str| {
                let is_on = effect.trigger == trigger;
                if ui.selectable_label(is_on, name).clicked() && !is_on {
                    ask(output, SlideAction::Trigger(at, trigger));
                }
            };
            choice(ui, None, common);
            for shape in &slide.shapes {
                ui.push_id(shape.id, |ui| choice(ui, Some(shape.id), &shape.name));
            }
        })
        .response
        .accessible_name(language.pick("Щелчок для запуска анимации", "Animation trigger"));
    ui.end_row();
}

/// Поле времени в секундах. Возвращает миллисекунды, когда набор закончен.
fn seconds(ui: &mut Ui, language: Language, title: &str, value: u32, least: f64) -> Option<u32> {
    let mut shown = f64::from(value) / 1000.0;
    let field = DragValue::new(&mut shown)
        .update_while_editing(false)
        .range(least..=600.0)
        .speed(0.05)
        .max_decimals(2)
        .custom_formatter(|value, _| fraction(value, language))
        .custom_parser(|text| text.replace(',', ".").trim().parse().ok());
    let field = ui.add(field).accessible_name(title);
    let next = (shown * 1000.0).round() as u32;
    let is_done = field.drag_stopped() || field.lost_focus();
    (is_done && next != value).then_some(next)
}

/// Переход к слайду и его время.
pub fn transition(ui: &mut Ui, language: Language, slide: &Slide, output: &mut Vec<Request>) {
    heading(ui, language.pick("Переход", "Transition"));
    let own = slide.transition.clone().unwrap_or_default();
    let mut ask_for = |next: Option<Transition>, is_field: bool| {
        // Переход без эффекта и без своего времени ничего не меняет.
        let next = next.filter(|own| own.kind.is_some() || own.after.is_some() || !own.on_click);
        let action = Action::from(SlideAction::Transition(next, false));
        output.push(match is_field {
            true => Request::Commit(action),
            false => action.into(),
        });
    };
    grid(ui, "transition", |ui| {
        label(ui, language.pick("Вид", "Effect"));
        let none = language.pick("Без перехода", "None");
        let name = own.kind.map_or(none, |kind| kind.title().1.get(language));
        ComboBox::from_id_salt("transition kind")
            .width(130.0)
            .height(420.0)
            .selected_text(name)
            .show_ui(ui, |ui| {
                if ui.selectable_label(own.kind.is_none(), none).clicked() {
                    ask_for(
                        Some(Transition {
                            kind: None,
                            ..own.clone()
                        }),
                        false,
                    );
                }
                for kind in TransitionKind::ALL {
                    let (code, name) = kind.title();
                    let is_on = own.kind.is_some_and(|known| known.title().0 == code);
                    if ui.selectable_label(is_on, name.get(language)).clicked() && !is_on {
                        ask_for(
                            Some(Transition {
                                kind: Some(kind),
                                ..own.clone()
                            }),
                            false,
                        );
                    }
                }
            })
            .response
            .accessible_name(language.pick("Вид перехода", "Transition effect"));
        ui.end_row();
        if let Some(kind) = own.kind {
            let options = kind.options();
            if !options.is_empty() {
                label(ui, language.pick("Вариант", "Option"));
                let current = kind.option().map_or("", |(_, name, _)| name.get(language));
                ComboBox::from_id_salt("transition option")
                    .width(130.0)
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (_, name, option) in options {
                            if ui
                                .selectable_label(option == kind, name.get(language))
                                .clicked()
                            {
                                ask_for(
                                    Some(Transition {
                                        kind: Some(option),
                                        ..own.clone()
                                    }),
                                    false,
                                );
                            }
                        }
                    })
                    .response
                    .accessible_name(language.pick("Вариант перехода", "Transition option"));
                ui.end_row();
            }
            let title = language.pick("Длится, с", "Duration, s");
            label(ui, title);
            if let Some(duration) = seconds(ui, language, title, own.duration, 0.05) {
                ask_for(
                    Some(Transition {
                        duration,
                        ..own.clone()
                    }),
                    true,
                );
            }
            ui.end_row();
        }
    });
    let mut on_click = own.on_click;
    let title = language.pick("Дальше по щелчку", "Advance on click");
    if ui.checkbox(&mut on_click, title).changed() {
        ask_for(
            Some(Transition {
                on_click,
                ..own.clone()
            }),
            false,
        );
    }
    ui.horizontal(|ui| {
        let mut is_timed = own.after.is_some();
        let title = language.pick("Само через, с", "After, s");
        if ui.checkbox(&mut is_timed, title).changed() {
            ask_for(
                Some(Transition {
                    after: is_timed.then_some(5000),
                    ..own.clone()
                }),
                false,
            );
        }
        if let Some(after) = own.after
            && let Some(after) = seconds(ui, language, title, after, 0.0)
        {
            ask_for(
                Some(Transition {
                    after: Some(after),
                    ..own.clone()
                }),
                true,
            );
        }
    });
    if ui
        .button(language.pick("Применить ко всем слайдам", "Apply to all slides"))
        .clicked()
    {
        ask(
            output,
            SlideAction::Transition(slide.transition.clone(), true),
        );
    }
}
