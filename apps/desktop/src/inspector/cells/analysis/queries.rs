//! Раздел «Запросы Power Query»: список, текст, шаги и загрузка.

use egui::{Button, TextEdit, Ui};
use ro_i18n::{Language, Phrase};
use ro_mashup::{Document, steps};
use ro_sheets::SheetsSession;
use ro_view_kit::Kit;

use super::database::Source;
use super::steps::Builder;
use super::{Panel, Work};
use crate::buttons::pill;
use crate::request::Request;

const TITLE: Phrase = Phrase::new("Запросы Power Query", "Power Query queries");

/// Запрос, который сейчас правят.
#[derive(Default)]
pub(super) struct Form {
    is_open: bool,
    name: String,
    text: String,
    /// Имя в книге. У нового запроса его ещё нет.
    known: Option<String>,
    is_removing: bool,
    base: Source,
    pub builder: Builder,
}

impl Form {
    pub fn start(&mut self, name: String, text: String) {
        *self = Self {
            is_open: true,
            name,
            text,
            ..Self::default()
        };
    }

    /// Дописывает шаг, который берёт таблицу из списка базы.
    pub fn open_table(&mut self, schema: &str, item: &str, language: Language) -> (String, String) {
        self.text = super::database::with_table(&self.text, schema, item, language);
        if self.known.is_none() {
            self.name = item.replace(['"', '.'], "_");
        }
        (self.name.trim().to_owned(), self.text.clone())
    }

    pub fn saved(&mut self) {
        self.known = Some(self.name.trim().to_owned());
    }
}

pub(super) fn show(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    panel.header(
        ui,
        TITLE.get(language),
        "power query",
        false,
        |panel, ui| {
            let model = session.model();
            let is_free = panel.pending.is_none();
            create(panel, ui, kit, session, output);
            let queries = &model.sources.queries;
            let mut chosen = None;
            for own in queries {
                let is_current = panel.queries.known.as_deref() == Some(&*own.name);
                let table = model.load_of(&own.name);
                let text = match &table {
                    Some(table) => format!("{} → {table}", own.name),
                    None => own.name.clone(),
                };
                if ui.selectable_label(is_current, text).clicked() && !is_current {
                    chosen = Some(own.clone());
                }
            }
            if let Some(own) = chosen {
                panel.queries.start(own.name.clone(), own.text);
                panel.queries.known = Some(own.name);
                panel.model.is_active = false;
                panel.shown = None;
                panel.problem = None;
                panel.asked.clear();
                panel.last = None;
            }
            let has_loads = queries.iter().any(|own| model.load_of(&own.name).is_some());
            let refresh = language.pick("Обновить все", "Refresh all");
            if has_loads && ui.add_enabled(is_free, Button::new(refresh)).clicked() {
                let task = panel.task(session, Work::RefreshQueries);
                panel.start(task, output);
            }
            if panel.queries.is_open {
                editor(panel, ui, kit, session, output);
            }
            panel.answer(ui, kit, session, false, output);
        },
    );
}

/// Новый запрос: из таблицы книги, из файла или пустой.
fn create(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let book = &session.model().book;
    ui.horizontal_wrapped(|ui| {
        let tables = book.tables();
        if !tables.is_empty() {
            let mut chosen = None;
            ui.menu_button(language.pick("Из таблицы", "From a table"), |ui| {
                for table in tables {
                    if ui.button(&table.name).clicked() {
                        chosen = Some(table.name.clone());
                        ui.close();
                    }
                }
            });
            if let Some(table) = chosen
                && let Ok(text) = session.model().query_over(&table)
            {
                let name = free(session, &table);
                panel.queries.start(name, text);
                panel.model.is_active = false;
            }
        }
        let title = language.pick("Из файла…", "From a file…");
        if ui.add(pill(title)).clicked() {
            panel.model.is_active = false;
            let task = panel.task(session, Work::PickFile);
            panel.start(task, output);
        }
        if ui.add(pill("PostgreSQL…")).clicked() {
            let base = &mut panel.queries.base;
            base.is_open = !base.is_open;
        }
        if ui.add(pill(language.pick("Пустой", "Blank"))).clicked() {
            let (source, base) = language.pick(("Источник", "Запрос"), ("Source", "Query"));
            let text = format!("let\n    {source} = {{1..10}}\nin\n    {source}");
            let name = free(session, base);
            panel.queries.start(name, text);
            panel.model.is_active = false;
        }
    });
    if panel.queries.base.is_open
        && let Some((name, text)) = panel.queries.base.show(ui, language)
    {
        panel.queries.start(free(session, &name), text);
        panel.model.is_active = false;
    }
    if book.tables().is_empty() && session.model().sources.queries.is_empty() {
        ui.small(language.pick(
            "Оформите данные таблицей, чтобы запрос мог их прочитать.",
            "Format the data as a table so that a query can read it.",
        ));
    }
}

/// Свободное имя запроса.
fn free(session: &SheetsSession, base: &str) -> String {
    let model = session.model();
    if model.query(base).is_none() {
        return base.to_owned();
    }
    (2..)
        .map(|number: u32| format!("{base} {number}"))
        .find(|name| model.query(name).is_none())
        .unwrap_or_default()
}

fn editor(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let is_free = panel.pending.is_none();
    ui.add_space(4.0);
    let form = &mut panel.queries;
    let label = ui.label(language.pick("Имя запроса", "Query name"));
    // Сохранённый запрос переименовывается отдельно, чтобы не сделать копию.
    ui.add_enabled(
        form.known.is_none(),
        TextEdit::singleline(&mut form.name).desired_width(f32::INFINITY),
    )
    .labelled_by(label.id);
    let label = ui.label(language.pick("Текст на языке M", "M formula text"));
    ui.add(
        TextEdit::multiline(&mut form.text)
            .code_editor()
            .desired_rows(8)
            .desired_width(f32::INFINITY),
    )
    .labelled_by(label.id);
    let (name, text) = (form.name.trim().to_owned(), form.text.clone());
    let known = form.known.clone();
    let mut work = None;
    if let Ok(steps) = Document::steps(&text)
        && steps.len() > 1
    {
        ui.label(language.pick("Показать шаг", "Show a step"));
        ui.horizontal_wrapped(|ui| {
            for step in steps {
                if ui.add_enabled(is_free, pill(&step)).clicked() {
                    work = Some(Work::TryQuery {
                        name: name.clone(),
                        text: text.clone(),
                        step: Some(step),
                    });
                }
            }
        });
    }
    build(panel, ui, kit, session, &mut work);
    ui.horizontal_wrapped(|ui| {
        let title = language.pick("Показать результат", "Show the result");
        if ui.add_enabled(is_free, Button::new(title)).clicked() {
            work = Some(Work::TryQuery {
                name: name.clone(),
                text: text.clone(),
                step: None,
            });
        }
        let is_loaded = session.model().load_of(&name).is_some();
        let title = if is_loaded {
            language.pick("Обновить таблицу", "Refresh the table")
        } else {
            language.pick("Загрузить на лист", "Load to a sheet")
        };
        if ui.add_enabled(is_free, Button::new(title)).clicked() {
            work = Some(Work::LoadQuery {
                name: name.clone(),
                text: text.clone(),
            });
        }
        let saved = session.model().query(&name).map(|own| own.text.as_str());
        let is_changed = saved != Some(text.trim());
        let title = language.pick("Сохранить запрос", "Save the query");
        if ui
            .add_enabled(is_free && is_changed, Button::new(title))
            .clicked()
        {
            let edit = session.model().set_query(&name, &text);
            panel.model.is_active = false;
            if panel.apply(session, edit, language, output) {
                panel.queries.saved();
            }
        }
        if let Some(known) = known {
            remove(panel, ui, kit, session, &known, output);
        }
    });
    if let Some(work) = work {
        panel.model.is_active = false;
        let task = panel.task(session, work);
        panel.start(task, output);
    }
}

/// Новый шаг кнопками и снятие последнего.
fn build(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    work: &mut Option<Work>,
) {
    let language = kit.language;
    let is_free = panel.pending.is_none();
    let form = &mut panel.queries;
    let own = form.name.trim().to_lowercase();
    let queries = session.model().sources.queries.iter();
    let others: Vec<String> = queries
        .map(|query| query.name.clone())
        .filter(|name| name.to_lowercase() != own)
        .collect();
    let mut changed = None;
    egui::CollapsingHeader::new(language.pick("Шаги без кода", "Steps without code"))
        .id_salt("query steps")
        .default_open(true)
        .show(ui, |ui| {
            ui.add_enabled_ui(is_free, |ui| {
                if let Some(step) = form.builder.show(ui, language, &others) {
                    changed = Some(form.builder.add(&form.text, &step, language));
                }
            });
            if let Ok(Some(shorter)) = steps::without_last(&form.text) {
                let title = language.pick("Убрать последний шаг", "Remove the last step");
                if ui.add_enabled(is_free, Button::new(title)).clicked() {
                    changed = Some(Ok(shorter));
                }
            }
        });
    match changed {
        Some(Ok(text)) => {
            form.text.clone_from(&text);
            *work = Some(Work::TryQuery {
                name: form.name.trim().to_owned(),
                text,
                step: None,
            });
        }
        Some(Err(fault)) => {
            panel.model.is_active = false;
            panel.last = None;
            panel.shown = None;
            panel.problem = Some(fault.message(language).to_owned());
        }
        None => {}
    }
}

fn remove(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    name: &str,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    if !panel.queries.is_removing {
        if ui
            .button(language.pick("Удалить…", "Remove…"))
            .on_hover_text(language.pick(
                "Загруженная таблица останется на листе",
                "The loaded table stays on the sheet",
            ))
            .clicked()
        {
            panel.queries.is_removing = true;
        }
        return;
    }
    if ui
        .button(language.pick("Удалить запрос", "Remove the query"))
        .clicked()
    {
        let edit = session.model().remove_query(name);
        panel.model.is_active = false;
        if panel.apply(session, edit, language, output) {
            panel.queries = Form::default();
        }
    }
    if ui.button(language.pick("Оставить", "Keep")).clicked() {
        panel.queries.is_removing = false;
    }
}
