//! Ввод названия и размера без изменения выделения в документе.
use egui::{CompletionPopup, Id, Key, Popup, ScrollArea, Suggestion, TextEdit, Ui};
use ro_i18n::Language;
use ro_view_kit::singleline;

fn matches(names: &[String], query: &str) -> Vec<Suggestion> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut ranked = Vec::new();
    for name in names {
        let lower = name.to_lowercase();
        if let Some(at) = lower.find(&query) {
            ranked.push(((lower != query, at != 0), name));
        }
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked
        .into_iter()
        .map(|(_, name)| Suggestion::new(name.clone()))
        .collect()
}

fn select_all(ui: &Ui, id: Id, text: &str) {
    use egui::text::{CCursor, CCursorRange, CharIndex};
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let end = CCursor::new(CharIndex(text.chars().count()));
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::default(), end)));
    state.store(ui.ctx(), id);
}

pub(crate) fn dropdown(ui: &mut Ui, title: &str) -> egui::Response {
    let r = ui
        .add_sized(
            [super::stepper::LIST_WIDTH, 28.],
            egui::Button::new("▾").min_size(egui::vec2(super::stepper::LIST_WIDTH, 28.)),
        )
        .on_hover_text(title);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.enabled(), title));
    r
}

fn list(ui: &mut Ui, title: &str, width: f32, items: impl FnOnce(&mut Ui)) {
    let button = dropdown(ui, title);
    Popup::menu(&button).show(|ui| {
        ui.set_width(width);
        ScrollArea::vertical().max_height(280.).show(ui, items);
    });
}

pub(crate) fn family(ui: &mut Ui, l: Language, names: &[String], current: &str) -> Option<String> {
    let id = ui.make_persistent_id("family-entry");
    let step = (ui.memory(|m| m.has_focus(id))
        && ui
            .data(|d| d.get_temp::<String>(id))
            .is_none_or(|t| t == current))
    .then(|| arrow(ui))
    .flatten();
    let chosen = entry(ui, l.pick("Шрифт", "Font"), names, current, false);
    if let Some(sign) = step
        && !names.is_empty()
    {
        let index = position(names, current);
        let name = names[wrapped(index, index - sign, names.len())].clone();
        select_all(ui, id, &name);
        remember(ui, id, true, name.clone());
        return (name != current).then_some(name);
    }
    chosen
}

// Если исходный шрифт отсутствует в системе, начинаем с ближайшего края списка.
pub(super) fn wrapped(current: i32, next: i32, count: usize) -> usize {
    if current < 0 && next < current {
        count - 1
    } else {
        next.rem_euclid(count as i32) as usize
    }
}

pub(super) fn position(names: &[String], current: &str) -> i32 {
    names
        .iter()
        .position(|n| n.eq_ignore_ascii_case(current))
        .map_or(-1, |i| i as i32)
}

fn arrow(ui: &Ui) -> Option<i32> {
    ui.input_mut(|i| {
        if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
            Some(1)
        } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
            Some(-1)
        } else {
            None
        }
    })
}

pub(crate) fn pick(
    ui: &mut Ui,
    title: &str,
    names: &[String],
    current: &str,
    custom: bool,
) -> Option<String> {
    super::stepper::with_list(ui, |ui| entry(ui, title, names, current, custom))
}

fn entry(
    ui: &mut Ui,
    title: &str,
    names: &[String],
    current: &str,
    custom: bool,
) -> Option<String> {
    let id = ui.make_persistent_id("family-entry");
    let mut text = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| current.to_owned());
    let (focused, escape, enter) = keys(ui, id);
    let output = CompletionPopup::new(id)
        .word_boundary(|_| false)
        .max_height(260.)
        .show(
            ui,
            singleline(&mut text)
                .desired_width(130.)
                .min_size(egui::vec2(130., 0.))
                .char_limit(128)
                .hint_text(title),
            |query| {
                if focused && query.text != current && !escape {
                    matches(names, query.text)
                } else {
                    Vec::new()
                }
            },
        );
    let field = output
        .text_edit
        .response
        .response
        .on_hover_text(if current.is_empty() { title } else { current });
    field.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, &text, &text, title);
        info.label = Some(title.to_owned());
        info
    });
    if field.gained_focus() {
        select_all(ui, id, &text);
    }
    let mut chosen = output.accepted.map(|s| s.insert);
    // Вставка текста и Enter могут попасть в один кадр до открытия подсказок.
    if enter && chosen.is_none() && text != current {
        chosen = matches(names, &text)
            .into_iter()
            .next()
            .map(|s| s.insert)
            .or_else(|| (custom && !text.trim().is_empty()).then(|| text.clone()));
    }
    list(ui, title, 216., |ui| {
        for name in names {
            if ui.selectable_label(name == current, name).clicked() {
                chosen = Some(name.clone());
                ui.close();
            }
        }
    });
    if escape || enter || chosen.is_some() {
        field.surrender_focus();
    }
    remember(ui, id, field.has_focus(), text);
    chosen.filter(|name| name != current)
}

fn keys(ui: &Ui, id: Id) -> (bool, bool, bool) {
    let focus = ui.memory(|m| m.has_focus(id));
    ui.input(|i| {
        (
            focus,
            focus && i.key_pressed(Key::Escape),
            focus && i.key_pressed(Key::Enter),
        )
    })
}

fn remember(ui: &Ui, id: Id, focused: bool, text: String) {
    ui.data_mut(|d| {
        if focused {
            d.insert_temp(id, text);
        } else {
            d.remove::<String>(id)
        }
    });
}

fn parse(text: &str, max: f64) -> Option<f64> {
    let n = text.trim().replace(',', ".").parse::<f64>().ok()?;
    (1.0..=max).contains(&n).then_some(n)
}

pub(crate) fn size(
    ui: &mut Ui,
    l: Language,
    current: Option<f64>,
    max: f64,
    width: f32,
) -> Option<f64> {
    let title = l.pick("Кегль", "Font size");
    let id = ui.make_persistent_id("size-entry");
    let mut text = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| current.map(|n| super::trim(n, l)).unwrap_or_default());
    let (focused, escape, enter) = keys(ui, id);
    let step = focused.then(|| arrow(ui)).flatten();
    let field = ui
        .add(
            singleline(&mut text)
                .id(id)
                .desired_width(width)
                .min_size(egui::vec2(width, 0.))
                .char_limit(10),
        )
        .on_hover_text(title);
    field.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, &text, &text, title);
        info.label = Some(title.to_owned());
        info
    });
    if field.gained_focus() {
        select_all(ui, id, &text);
    }
    let mut chosen = None;
    if let Some(sign) = step
        && !escape
    {
        let n = (parse(&text, max).or(current).unwrap_or(11.) + f64::from(sign)).clamp(1., max);
        text = super::trim(n, l);
        select_all(ui, id, &text);
        chosen = (Some(n) != current).then_some(n);
    }
    if !escape && (enter || field.lost_focus()) && current.is_none_or(|n| text != super::trim(n, l))
    {
        chosen = parse(&text, max);
    }
    if field.has_focus() && !text.is_empty() && parse(&text, max).is_none() {
        ui.painter().line_segment(
            [
                field.rect.left_bottom() + egui::vec2(6., -3.),
                field.rect.right_bottom() - egui::vec2(3., 3.),
            ],
            (2., ui.visuals().error_fg_color),
        );
    }
    list(ui, title, 68., |ui| {
        for n in super::SIZES {
            if ui
                .selectable_label(current == Some(n), super::trim(n, l))
                .clicked()
            {
                chosen = Some(n);
                ui.close();
            }
        }
    });
    if escape || enter || (chosen.is_some() && step.is_none()) {
        field.surrender_focus();
    }
    remember(ui, id, field.has_focus(), text);
    chosen.filter(|n| Some(*n) != current)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn font_steps_wrap_from_missing_and_known_families() {
        assert_eq!(wrapped(-1, -2, 3), 2);
        assert_eq!(wrapped(-1, 0, 3), 0);
        assert_eq!(wrapped(0, -1, 3), 2);
        assert_eq!(wrapped(2, 3, 3), 0);
    }
    #[test]
    fn font_matches_prioritize_exact_and_prefix() {
        let names = ["New York", "Yorkshire", "York", "Times New Roman"].map(String::from);
        let found = |q| {
            matches(&names, q)
                .into_iter()
                .map(|s| s.insert)
                .collect::<Vec<_>>()
        };
        assert_eq!(found("yOrK"), ["York", "Yorkshire", "New York"]);
        assert_eq!(found("times new"), ["Times New Roman"]);
        assert!(found("   ").is_empty());
    }
    #[test]
    fn font_size_validates_localized_numbers() {
        for value in ["12,5", "12.5"] {
            assert_eq!(parse(value, 409.), Some(12.5));
        }
        for value in ["NaN", "inf", "0", "-1", "410", "a"] {
            assert_eq!(parse(value, 409.), None);
        }
    }

    #[test]
    fn font_keyboard_cycles_when_the_query_is_unchanged() {
        let names = ["Arial", "New York", "Times New Roman"].map(String::from);
        let mut current = names[0].clone();
        let mut stage = ro_stage::Stage::new(480., 300.);
        for (key, index) in [
            (None, 0),
            (Some(Key::ArrowDown), 1),
            (Some(Key::ArrowDown), 2),
            (Some(Key::ArrowUp), 1),
        ] {
            let events = key
                .map(|k| ro_stage::key(k, egui::Modifiers::NONE))
                .unwrap_or_default();
            stage.frame(events, |ui| {
                ui.horizontal(|ui| {
                    if key.is_none() {
                        let id = ui.make_persistent_id("family-entry");
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                    if let Some(name) = family(ui, Language::Russian, &names, &current) {
                        current = name;
                    }
                });
            });
            assert_eq!(current, names[index]);
        }
    }

    #[test]
    fn font_keyboard_accepts_second_multiword_suggestion() {
        let names = ["Times New Roman", "Times New Roman Special"].map(String::from);
        let mut stage = ro_stage::Stage::new(480., 300.);
        let mut request = true;
        let mut chosen = None;
        for events in [
            vec![],
            ro_stage::text("times new"),
            vec![],
            ro_stage::key(Key::ArrowDown, egui::Modifiers::NONE),
            ro_stage::key(Key::Enter, egui::Modifiers::NONE),
        ] {
            stage.frame(events, |ui| {
                ui.horizontal(|ui| {
                    let id = ui.make_persistent_id("family-entry");
                    if request {
                        ui.memory_mut(|m| m.request_focus(id));
                        request = false;
                    }
                    if let Some(name) = family(ui, Language::Russian, &names, "Arial") {
                        assert!(chosen.replace(name).is_none());
                    }
                });
            });
        }
        assert_eq!(chosen.as_ref(), Some(&names[1]));
    }
}
