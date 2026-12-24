//! Подбор параметра и отчёт по сценариям в фоне: книга пересчитывается
//! десятки раз.

use egui::Context;
use ro_calc::{CellKey, SheetId, Value};
use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_sheets::{Found, Goal, SheetsTransaction};
use ro_shell::{Lost, Target};
use ro_tasks::Cancel;

use crate::app::App;
use crate::jobs::Report;

const OUTDATED: Phrase = Phrase::new(
    "книга изменилась во время расчёта, повторите",
    "the workbook changed during the calculation, try again",
);

pub fn number(value: f64, language: Language) -> String {
    let format = ro_sheets::NumberFormat::default();
    format.render(&Value::Number(value), language, false).text
}

impl App {
    pub(crate) fn seek_goal(&mut self, goal: Goal) {
        let language = self.window.language;
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Sheets(opened) = &tab.document else {
            return;
        };
        let target = tab.target();
        let model = opened.session.model().clone();
        let cancel = Cancel::new();
        let title = Phrase::new("Подбор параметра", "Goal seek");
        self.jobs.start(title, Some(cancel.clone()), move || {
            let found = model.seek_goal(goal, &|| cancel.is_cancelled());
            let found = found.map_err(|error| error.localize(language));
            Report::Sought(target, goal, found)
        });
    }

    pub(crate) fn report_scenarios(&mut self, sheet: SheetId, results: Vec<CellKey>) {
        let language = self.window.language;
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Sheets(opened) = &tab.document else {
            return;
        };
        let target = tab.target();
        let model = opened.session.model().clone();
        let title = Phrase::new("Отчёт по сценариям", "Scenario report");
        self.jobs.start(title, None, move || {
            let edit = model.scenario_report(sheet, &results);
            let edit = edit.map_err(|error| error.localize(language));
            Report::SheetEdit(target, edit.map(Box::new))
        });
    }

    pub(crate) fn sheet_edited(
        &mut self,
        target: &Target,
        result: Result<Box<SheetsTransaction>, String>,
    ) {
        let language = self.window.language;
        let done = match (result, self.window.resolve(target)) {
            (_, Err(Lost::Closed)) => return,
            (Err(reason), _) => Err(reason),
            (Ok(_), Err(Lost::Outdated)) => Err(OUTDATED.get(language).to_owned()),
            (Ok(_), Ok(tab)) if tab.document.read_only().is_some() => Err(language
                .pick(
                    "Книга доступна только для чтения.",
                    "The workbook is read-only.",
                )
                .to_owned()),
            (Ok(edit), Ok(tab)) => match &mut tab.document {
                OpenDocument::Sheets(opened) => {
                    let done = opened.session.commit(*edit);
                    done.map(drop).map_err(|error| error.localize(language))
                }
                _ => Ok(()),
            },
        };
        if let Err(reason) = done {
            self.complain(&reason);
        }
        self.wants_focus = true;
    }

    pub(crate) fn goal_found(
        &mut self,
        ctx: &Context,
        target: &Target,
        goal: Goal,
        result: Result<Found, String>,
    ) {
        let language = self.window.language;
        let done = match (result, self.window.resolve(target)) {
            (_, Err(Lost::Closed)) => return,
            (Err(reason), _) => Err(reason),
            (Ok(_), Err(Lost::Outdated)) => Err(OUTDATED.get(language).to_owned()),
            (Ok(found), Ok(tab)) => {
                let OpenDocument::Sheets(opened) = &mut tab.document else {
                    return;
                };
                let book = opened.session.model();
                let place = book.address(goal.input);
                let (input, reached) = (
                    number(found.input, language),
                    number(found.reached, language),
                );
                if found.is_exact {
                    let edit = book.reach_goal(goal, found);
                    let done = opened.session.commit(edit);
                    done.map_err(|error| error.localize(language)).map(|_| {
                        tr!(
                            language,
                            "Найдено: {place} = {input}",
                            "Found: {place} = {input}"
                        )
                    })
                } else {
                    Err(tr!(
                        language,
                        "нужный результат не найден. Ближайший — {reached} при {place} = {input}, ячейка не изменена",
                        "the wanted result was not found. The closest is {reached} with {place} = {input}, the cell was not changed"
                    ))
                }
            }
        };
        match done {
            Ok(text) => self.say(ctx, text),
            Err(reason) => self.complain(&reason),
        }
        self.wants_focus = true;
    }
}
