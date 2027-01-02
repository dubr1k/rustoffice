//! Раздел «Запросы Power Query»: список, текст, шаги и загрузка.

use egui::{Button, TextEdit, Ui};
use ro_i18n::{Language, Phrase, tr};
use ro_mashup::steps::{self, Step};
use ro_mashup::{Document, Fault};
use ro_sheets::SheetsSession;
use ro_view_kit::Kit;

use super::access::Address;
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
    address: Address,
    pub builder: Builder,
    /// Шаг, который смотрят и правят. Без него — ответ запроса.
    current: Option<String>,
    /// Новое имя этого шага.
    title: String,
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
        if ui
            .add(pill(language.pick("Из папки…", "From a folder…")))
            .on_hover_text(language.pick(
                "Сложить все таблицы CSV или книги папки в одну.",
                "Stack all CSV files or workbooks of a folder into one table.",
            ))
            .clicked()
        {
            panel.model.is_active = false;
            let task = panel.task(session, Work::PickFolder);
            panel.start(task, output);
        }
        if ui
            .add(pill(language.pick("Из интернета…", "From the web…")))
            .clicked()
        {
            let form = &mut panel.queries;
            form.address.is_open = !form.address.is_open;
            form.base.is_open = false;
        }
        if ui.add(pill("PostgreSQL…")).clicked() {
            let form = &mut panel.queries;
            form.base.is_open = !form.base.is_open;
            form.address.is_open = false;
        }
        if ui.add(pill(language.pick("Пустой", "Blank"))).clicked() {
            let (source, base) = language.pick(("Источник", "Запрос"), ("Source", "Query"));
            let text = format!("let\n    {source} = {{1..10}}\nin\n    {source}");
            let name = free(session, base);
            panel.queries.start(name, text);
            panel.model.is_active = false;
        }
    });
    if panel.queries.address.is_open
        && let Some((name, text)) = panel.queries.address.show(ui, language)
    {
        panel.queries.start(free(session, &name), text);
        panel.model.is_active = false;
    }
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
    let steps = Document::steps(&text).unwrap_or_default();
    if steps.len() > 1 {
        ui.label(language.pick("Показать шаг", "Show a step"));
        ui.horizontal_wrapped(|ui| {
            for step in &steps {
                let is_current = form.current.as_ref() == Some(step);
                let button = pill(step).selected(is_current);
                if ui.add_enabled(is_free, button).clicked() {
                    form.choose((!is_current).then(|| step.clone()));
                    work = Some(form.preview());
                }
            }
        });
    }
    build(panel, ui, kit, session, &mut work);
    ui.horizontal_wrapped(|ui| {
        let title = language.pick("Показать результат", "Show the result");
        if ui.add_enabled(is_free, Button::new(title)).clicked() {
            panel.queries.choose(None);
            work = Some(panel.queries.preview());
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
    let steps = Document::steps(&form.text).unwrap_or_default();
    form.current = form.current.take().filter(|own| steps.contains(own));
    let mut changed = None;
    egui::CollapsingHeader::new(language.pick("Шаги без кода", "Steps without code"))
        .id_salt("query steps")
        .default_open(true)
        .show(ui, |ui| {
            ui.add_enabled_ui(is_free, |ui| {
                if let Some(own) = &form.current {
                    let text = tr!(
                        language,
                        "Новый шаг встанет после «{own}».",
                        "The new step goes after {own}."
                    );
                    ui.small(text);
                }
                if let Some(step) = form.builder.show(ui, language, &others) {
                    changed = Some(form.add(&step, &steps, language));
                }
                if let Some(result) = form.step(ui, language, &steps) {
                    changed = Some(result);
                }
            });
        });
    match changed {
        Some(Ok(())) => *work = Some(form.preview()),
        Some(Err(fault)) => {
            panel.model.is_active = false;
            panel.last = None;
            panel.shown = None;
            panel.problem = Some(fault.message(language).to_owned());
        }
        None => {}
    }
}

impl Form {
    fn choose(&mut self, step: Option<String>) {
        self.title = step.clone().unwrap_or_default();
        self.current = step;
    }

    fn preview(&self) -> Work {
        Work::TryQuery {
            name: self.name.trim().to_owned(),
            text: self.text.clone(),
            step: self.current.clone(),
        }
    }

    /// Ставит шаг после выбранного или в конец запроса.
    fn add(&mut self, step: &Step, known: &[String], language: Language) -> Result<(), Fault> {
        let after = self.current.clone();
        let text = self
            .builder
            .add(&self.text, after.as_deref(), step, language)?;
        if after.is_some() {
            // Дальше смотрят на то, что дал новый шаг.
            let steps = Document::steps(&text)?;
            self.choose(steps.into_iter().find(|own| !known.contains(own)));
        }
        self.text = text;
        Ok(())
    }

    /// Имя выбранного шага и удаление его или последнего.
    fn step(
        &mut self,
        ui: &mut Ui,
        language: Language,
        steps: &[String],
    ) -> Option<Result<(), Fault>> {
        let mut changed = None;
        if let Some(own) = self.current.clone() {
            let label = ui.label(language.pick("Имя шага", "Step name"));
            ui.add(TextEdit::singleline(&mut self.title).desired_width(f32::INFINITY))
                .labelled_by(label.id);
            let new = self.title.trim().to_owned();
            let title = language.pick("Переименовать шаг", "Rename the step");
            let is_ready = !new.is_empty() && new != own;
            if ui.add_enabled(is_ready, Button::new(title)).clicked() {
                changed = Some(steps::rename(&self.text, &own, &new).map(|text| {
                    self.text = text;
                    self.choose(Some(new));
                }));
            }
        }
        let (title, own) = match &self.current {
            Some(own) => (language.pick("Убрать этот шаг", "Remove this step"), own),
            None => (
                language.pick("Убрать последний шаг", "Remove the last step"),
                steps.last()?,
            ),
        };
        let is_first = steps.first() == Some(own);
        let own = own.clone();
        if !is_first && ui.button(title).clicked() {
            changed = Some(steps::remove(&self.text, &own).map(|text| {
                self.text = text;
                self.choose(None);
            }));
        }
        changed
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
