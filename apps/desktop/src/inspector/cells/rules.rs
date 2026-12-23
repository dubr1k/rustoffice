//! Список правил условного форматирования и его правка.

use egui::{Label, RichText, Ui};
use ro_calc::Range;
use ro_i18n::Localize;
use ro_sheets::{ConditionalRule, SheetsSession};
use ro_shell::Action;
use ro_shell::actions::{CellAction, RuleAction};
use ro_view_kit::{Kit, rgb};

use super::draft::{Draft, Step};
use super::heading;
use crate::request::Request;

/// Состояние списка: показывать ли весь лист и какое правило заполняют.
#[derive(Default)]
pub struct Rules {
    is_whole: bool,
    draft: Option<Draft>,
    error: Option<String>,
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    state: &mut Rules,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (book, selection) = (session.model(), session.selection());
    let (sheet, area) = (selection.sheet, selection.range());
    heading(
        ui,
        language.pick("Условное форматирование", "Conditional formatting"),
    );
    // Черновик относится к листу и документу, где его начали.
    let home = (session.id(), sheet);
    if state.draft.as_ref().is_some_and(|draft| draft.home != home) {
        state.draft = None;
        state.error = None;
    }
    if let Some(draft) = &mut state.draft {
        match draft.show(ui, kit) {
            Step::Edit => {}
            Step::Cancel => {
                state.draft = None;
                state.error = None;
            }
            Step::Save => {
                let today = book.book.environment.now;
                let built = draft.build(language, today).and_then(|rule| {
                    let known = draft.index;
                    match known {
                        Some(index) => book.replace_rule(sheet, index, rule.clone()),
                        None => book.add_rule(sheet, rule.clone(), 0),
                    }?;
                    Ok(match known {
                        Some(index) => RuleAction::Replace(index, Box::new(rule)),
                        None => RuleAction::Add(Box::new(rule)),
                    })
                });
                match built {
                    Ok(action) => {
                        send(output, action);
                        state.draft = None;
                        state.error = None;
                    }
                    Err(error) => state.error = Some(error.localize(language)),
                }
            }
        }
        if let Some(error) = &state.error {
            let error = RichText::new(error).color(kit.colors.error);
            ui.add(Label::new(error).wrap());
        }
        return;
    }
    let rules = book.rules(sheet);
    if !rules.is_empty() {
        let label = language.pick("Все правила листа", "All rules of the sheet");
        ui.checkbox(&mut state.is_whole, label);
    }
    let shown = |rule: &ConditionalRule| state.is_whole || rule.touches(area);
    let mut edited = None;
    for (index, rule) in rules.iter().enumerate().filter(|(_, rule)| shown(rule)) {
        ui.push_id(index, |ui| {
            if item(ui, kit, rule, (index, rules.len()), output) {
                edited = Some(Draft::edit(home, index, rule, language));
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(language.pick("Новое правило", "New rule"))
            .clicked()
        {
            edited = Some(Draft::new(home, area));
        }
        let touches = |rule: &ConditionalRule| !rule.is_foreign() && rule.touches(area);
        if rules.iter().any(touches)
            && ui
                .button(language.pick("Снять с выделения", "Clear from selection"))
                .clicked()
        {
            send(output, RuleAction::Clear);
        }
    });
    if edited.is_some() {
        state.draft = edited;
    }
}

fn send(output: &mut Vec<Request>, action: RuleAction) {
    output.push(Action::from(CellAction::Rules(action)).into());
}

/// Строка списка. `true` — правило открывают для правки.
fn item(
    ui: &mut Ui,
    kit: &Kit,
    rule: &ConditionalRule,
    (index, count): (usize, usize),
    output: &mut Vec<Request>,
) -> bool {
    let language = kit.language;
    let mut title = RichText::new(rule.describe(language));
    if let Some(color) = rule.format.fill {
        title = title.background_color(rgb(color));
    }
    if let Some(color) = rule.format.color {
        title = title.color(rgb(color));
    }
    if rule.format.bold == Some(true) {
        title = title.strong();
    }
    ui.add(Label::new(title).wrap());
    let area = short(&rule.ranges);
    ui.add(Label::new(RichText::new(area).weak().small()).truncate());
    if rule.is_foreign() {
        return false;
    }
    let mut is_edited = false;
    ui.horizontal_wrapped(|ui| {
        is_edited = ui.small_button(language.pick("Изменить", "Edit")).clicked();
        let up = ui.add_enabled(index > 0, egui::Button::new("↑").small());
        let up = up.on_hover_text(language.pick("Выше: важнее", "Up: higher priority"));
        if up.clicked() {
            let to = index - 1;
            send(output, RuleAction::Move { index, to });
        }
        let down = ui.add_enabled(index + 1 < count, egui::Button::new("↓").small());
        let down = down.on_hover_text(language.pick("Ниже", "Down"));
        if down.clicked() {
            let to = index + 1;
            send(output, RuleAction::Move { index, to });
        }
        if ui
            .small_button(language.pick("Удалить", "Delete"))
            .clicked()
        {
            send(output, RuleAction::Remove(index));
        }
    });
    is_edited
}

/// Первые области правила: после чистки их бывает много.
fn short(ranges: &[Range]) -> String {
    const SHOWN: usize = 4;
    let first: Vec<String> = ranges.iter().take(SHOWN).map(Range::to_string).collect();
    let tail = if ranges.len() > SHOWN { ", …" } else { "" };
    first.join(", ") + tail
}
