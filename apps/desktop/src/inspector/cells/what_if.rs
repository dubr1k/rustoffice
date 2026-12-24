//! Анализ «что если»: подбор параметра и сценарии.

use crate::buttons::pill;
use egui::{RichText, Ui};
use ro_calc::{CellKey, SheetId, Value};
use ro_i18n::{Language, Phrase};
use ro_session::DocumentId;
use ro_sheets::{Entry, Goal, SheetsSession, Workbook, parse_entry};
use ro_shell::actions::{CellAction, ScenarioAction};
use ro_view_kit::Kit;

use crate::request::Request;

const TITLE: Phrase = Phrase::new("Анализ «что если»", "What-if analysis");

#[derive(Default)]
pub(super) struct Panel {
    place: Option<(DocumentId, SheetId)>,
    /// Ячейка с формулой, нужный результат и изменяемая ячейка.
    target: String,
    wanted: String,
    input: String,
    /// Имя и примечание нового сценария.
    name: String,
    comment: String,
    results: String,
    /// Раздел открыла команда.
    is_open: bool,
    wants_focus: bool,
}

impl Panel {
    pub fn open(&mut self) {
        self.is_open = true;
        self.wants_focus = true;
    }
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    panel: &mut Panel,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let sheet = session.selection().sheet;
    if panel.place != Some((session.id(), sheet)) {
        *panel = Panel {
            place: Some((session.id(), sheet)),
            is_open: panel.is_open,
            wants_focus: panel.wants_focus,
            ..Panel::default()
        };
    }
    let is_asked = std::mem::take(&mut panel.is_open);
    let header = egui::CollapsingHeader::new(TITLE.get(language))
        .id_salt("what if")
        .open(is_asked.then_some(true));
    header.show(ui, |ui| {
        goal(ui, language, session, panel, output);
        ui.add_space(6.0);
        scenarios(ui, language, session, panel, output);
    });
}

fn field(ui: &mut Ui, title: &str, text: &mut String) -> egui::Response {
    let label = ui.label(title);
    let field = ro_view_kit::singleline(text).desired_width(f32::INFINITY);
    ui.add(field).labelled_by(label.id)
}

fn cell(book: &Workbook, sheet: SheetId, text: &str) -> Option<CellKey> {
    let (home, range) = book.parse_range(text.trim(), sheet)?;
    range.is_single().then(|| CellKey::new(home, range.start))
}

fn wanted(text: &str, language: Language) -> Option<f64> {
    match parse_entry(text.trim(), language, 0.0) {
        Entry::Value {
            value: Value::Number(number),
            ..
        } => Some(number),
        _ => None,
    }
}

fn goal(
    ui: &mut Ui,
    language: Language,
    session: &SheetsSession,
    panel: &mut Panel,
    output: &mut Vec<Request>,
) {
    let (book, key) = (session.model(), session.selection().key());
    ui.label(RichText::new(language.pick("Подбор параметра", "Goal seek")).strong());
    if panel.target.is_empty() && book.book.formula(key).is_some() {
        panel.target = key.cell.to_string();
    }
    let title = language.pick("Ячейка с формулой", "Formula cell");
    let first = field(ui, title, &mut panel.target);
    if std::mem::take(&mut panel.wants_focus) {
        first.request_focus();
        first.scroll_to_me(None);
    }
    let title = language.pick("Нужный результат", "Wanted result");
    field(ui, title, &mut panel.wanted);
    let title = language.pick("Изменяя ячейку", "By changing cell");
    field(ui, title, &mut panel.input);
    let target = cell(book, key.sheet, &panel.target);
    let input = cell(book, key.sheet, &panel.input);
    let ready = target.zip(input).zip(wanted(&panel.wanted, language));
    let button = egui::Button::new(language.pick("Подобрать", "Seek"));
    let clicked = ui.add_enabled(ready.is_some(), button).clicked();
    if let (true, Some(((target, input), wanted))) = (clicked, ready) {
        output.push(Request::SeekGoal(Goal {
            target,
            wanted,
            input,
        }));
    }
}

fn scenarios(
    ui: &mut Ui,
    language: Language,
    session: &SheetsSession,
    panel: &mut Panel,
    output: &mut Vec<Request>,
) {
    let (book, selection) = (session.model(), session.selection());
    let sheet = selection.sheet;
    let mut run = |action: ScenarioAction| {
        output.push(Request::Commit(CellAction::Scenario(action).into()));
    };
    ui.label(RichText::new(language.pick("Сценарии", "Scenarios")).strong());
    let mut has_any = false;
    for own in book.shown_scenarios(sheet) {
        has_any = true;
        ui.push_id(("scenario", &own.name), |ui| {
            ui.horizontal_wrapped(|ui| {
                let cells = own.cells.iter().map(|(cell, _)| cell.to_string());
                let mut hover = cells.collect::<Vec<_>>().join(", ");
                if !own.comment.is_empty() {
                    hover.push('\n');
                    hover.push_str(&own.comment);
                }
                ui.label(&own.name).on_hover_text(hover);
                let title = language.pick("Показать", "Show");
                if ui.add(pill(title)).clicked() {
                    run(ScenarioAction::Show(own.name.clone()));
                }
                let title = language.pick("Удалить", "Delete");
                if ui.add(pill(title)).clicked() {
                    run(ScenarioAction::Remove(own.name.clone()));
                }
            });
        });
    }
    let title = language.pick("Имя сценария", "Scenario name");
    field(ui, title, &mut panel.name);
    let title = language.pick("Примечание", "Comment");
    field(ui, title, &mut panel.comment);
    let is_known = book.scenario(sheet, &panel.name).is_some();
    let title = match is_known {
        true => language.pick(
            "Обновить значениями выделения",
            "Update with the selected values",
        ),
        false => language.pick("Сохранить значения выделения", "Save the selected values"),
    };
    let button = egui::Button::new(title);
    let is_ready = !panel.name.trim().is_empty();
    if ui.add_enabled(is_ready, button).clicked() {
        run(ScenarioAction::Set {
            name: std::mem::take(&mut panel.name),
            comment: std::mem::take(&mut panel.comment),
        });
    }
    if !has_any {
        return;
    }
    let title = language.pick("Ячейки результата", "Result cells");
    field(ui, title, &mut panel.results).on_hover_text(language.pick(
        "Адреса через точку с запятой, например B10; Итоги!C2",
        "Addresses separated with semicolons, such as B10; Totals!C2",
    ));
    let mut results = Vec::new();
    let mut is_good = true;
    for part in panel
        .results
        .split(';')
        .filter(|part| !part.trim().is_empty())
    {
        match book.parse_range(part.trim(), sheet) {
            Some((home, range)) => {
                results.extend(range.cells().take(64).map(|cell| CellKey::new(home, cell)));
            }
            None => is_good = false,
        }
    }
    let button = egui::Button::new(language.pick("Отчёт на новом листе", "Report on a new sheet"));
    if ui
        .add_enabled(is_good && !results.is_empty(), button)
        .clicked()
    {
        output.push(Request::ReportScenarios(sheet, results));
    }
}
