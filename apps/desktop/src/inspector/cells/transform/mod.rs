//! Предпросмотр полного результата отдельный от быстрой выборки исходных строк.
//! Применяем именно ту транзакцию, по которой показано содержимое нового листа.

mod controls;

use egui::Ui;
use ro_calc::Area;
use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_session::{DocumentId, Revision};
use ro_sheets::{SheetsSession, Transform, TransformResult};
use ro_shell::Target;
use ro_tasks::Cancel;

use crate::app::App;
use crate::jobs::Report;
use crate::request::Request;

const TITLE: Phrase = Phrase::new("Преобразовать диапазон", "Transform range");

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Query {
    document: DocumentId,
    revision: Revision,
    source: Area,
    name: String,
    plan: Transform,
    local: bool,
}

pub(crate) struct Ready {
    target: Target,
    query: Query,
    result: Result<TransformResult, String>,
}

impl Ready {
    pub(crate) fn is_local(&self) -> bool {
        self.query.local
    }
}

impl App {
    pub(crate) fn preview_range(&mut self, query: Query) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Sheets(opened) = &tab.document else {
            return;
        };
        let target = tab.target();
        if target.document != query.document || target.revision != query.revision {
            self.complain(self.window.language.pick(
                "Книга изменилась. Повторите расчёт.",
                "The workbook changed. Calculate again.",
            ));
            return;
        }
        let lang = self.window.language;
        let model = opened.session.model().clone();
        let cancel = Cancel::new();
        self.jobs.start(TITLE, Some(cancel.clone()), move || {
            let result = model
                .transform_range(query.source, &query.name, &query.plan, &|| {
                    cancel.is_cancelled()
                })
                .map_err(|error| error.localize(lang));
            Report::RangeReady(Box::new(Ready {
                target,
                query,
                result,
            }))
        });
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    local: bool,
    document: Option<DocumentId>,
    form: controls::Form,
    pending: Option<Query>,
    ready: Option<Ready>,
}

impl Panel {
    pub(crate) fn job_failed(&mut self, title: Phrase) {
        if title == TITLE {
            self.pending = None;
        }
    }

    pub(crate) fn receive(&mut self, ready: Ready) {
        if self.pending.as_ref() == Some(&ready.query) {
            self.pending = None;
            self.ready = Some(ready);
        }
    }

    pub(crate) fn show_local(
        &mut self,
        ui: &mut Ui,
        lang: Language,
        session: &SheetsSession,
        output: &mut Vec<Request>,
    ) {
        self.local = true;
        self.show(ui, lang, session, output);
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        lang: Language,
        session: &SheetsSession,
        output: &mut Vec<Request>,
    ) {
        if self.document != Some(session.id()) {
            *self = Self {
                document: Some(session.id()),
                local: self.local,
                ..Default::default()
            };
            self.form.name = lang.pick("Результат", "Result").into();
            if self.local {
                self.form.suggest(lang);
            }
        }
        let selection = session.selection();
        let source = Area::new(selection.sheet, selection.range());
        let current = |q: &Query| q.source == source && q.revision == session.revision();
        if self.ready.as_ref().is_some_and(|r| !current(&r.query)) {
            self.ready = None;
        }
        if self.pending.as_ref().is_some_and(|q| !current(q)) {
            self.pending = None;
        }
        egui::CollapsingHeader::new(TITLE.get(lang))
            .id_salt(("transform_range",self.local))
            .show(ui, |ui| {
                let range = source.range;
                if range.rows() < 2 {
                    ui.label(lang.pick(
                        "Выделите заголовки и строки данных.",
                        "Select headers and data rows.",
                    ));
                    return;
                }
                if self.local {
                    if let Some(sheet) = session.model().book.sheet(source.sheet) {
                        ui.strong(format!("{}!{range}", sheet.name));
                    }
                    ui.label(lang.pick("Предлагаю убрать одинаковые строки. Проверьте столбцы и заголовки. На новый лист попадут только значения.","Try removing duplicate rows. Check columns and headers. The new sheet will contain values only."));
                }
                let count = range.rows() - 1;
                ui.label(tr!(
                    lang,
                    "{range} · строк данных: {count}",
                    "{range} · data rows: {count}"
                ));
                let Some(plan) = self.form.show(ui, lang, range.columns()) else {
                    self.ready = None;
                    return;
                };
                let query = Query {
                    document: session.id(),
                    local: self.local,
                    revision: session.revision(),
                    source,
                    name: self.form.name.trim().to_owned(),
                    plan,
                };
                if self.ready.as_ref().is_some_and(|r| r.query != query) {
                    self.ready = None;
                }
                let pending = self.pending.as_ref() == Some(&query);
                let name = lang.pick("Рассчитать и показать", "Calculate preview");
                if ui.add_enabled(!pending, egui::Button::new(name)).clicked() {
                    self.pending = Some(query.clone());
                    self.ready = None;
                    output.push(Request::PreviewRange(Box::new(query)));
                    return;
                }
                if pending {
                    ui.spinner();
                }
                let Some(ready) = &self.ready else { return };
                match &ready.result {
                    Err(message) => {
                        ui.label(message.as_str());
                    }
                    Ok(result) => {
                        if self.local {
                            ui.strong(format!("{range} → {}", ready.query.name));
                            if ready.query.plan.distinct && result.rows < result.matched {
                                ui.label(lang.pick("Часть строк совпала по выбранным столбцам.","Some rows matched on the selected columns."));
                            }
                        }
                        preview(ui, lang, result);
                        let button =
                            lang.pick("Создать лист со значениями", "Create values-only sheet");
                        if ui.button(button).clicked()
                            && let Some(Ready {
                                target,
                                result: Ok(report),
                                ..
                            }) = self.ready.take()
                        {
                            output.push(Request::ApplyRange(target, Box::new(report.edit)));
                        }
                    }
                }
            });
    }
}

fn preview(ui: &mut Ui, lang: Language, result: &TransformResult) {
    let (matched, rows) = (result.matched, result.rows);
    ui.label(tr!(
        lang,
        "Отобрано строк: {matched}. В результате: {rows}",
        "Matching rows: {matched}. Output rows: {rows}"
    ));
    if rows > 100 {
        ui.label(lang.pick(
            "Показаны первые 100 строк результата.",
            "Showing the first 100 output rows.",
        ));
    }
    egui::ScrollArea::both()
        .id_salt("range_result")
        .max_height(190.)
        .show(ui, |ui| {
            egui::Grid::new("transformed_rows")
                .striped(true)
                .max_col_width(150.)
                .show(ui, |ui| {
                    for (index, row) in result.preview.iter().enumerate() {
                        for value in row {
                            let text = if let Some((end, _)) = value.char_indices().nth(128) {
                                egui::RichText::new(format!("{}…", &value[..end]))
                            } else {
                                egui::RichText::new(value.as_str())
                            };
                            let label = if index == 0 { text.strong() } else { text };
                            ui.add(egui::Label::new(label).truncate());
                        }
                        ui.end_row();
                    }
                });
        });
}
