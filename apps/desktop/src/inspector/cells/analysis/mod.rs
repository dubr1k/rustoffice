//! Запросы Power Query и модель данных в панели свойств.
//!
//! Расчёт идёт в фоне над снимком книги. На лист попадает ровно та правка,
//! которую подготовил расчёт, и только если книга за это время не изменилась.

mod access;
mod database;
mod model;
mod queries;
mod steps;

use std::sync::{Mutex, PoisonError};

use access::{Access, Outside};
use database::Bases;
use egui::{RichText, Ui};
use rfd::AsyncFileDialog;
use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_mashup::steps::ColumnType;
use ro_postgres::Login;
use ro_session::{DocumentId, Model as _, Revision};
use ro_sheets::{
    EditError, GridLook, Loaded, Operation, PivotEdit, PivotId, PivotPlace, PivotSource, PivotSpec,
    QueryGrid, SheetsSession, SheetsTransaction, Workbook,
};
use ro_shell::Target;
use ro_tasks::Cancel;
use ro_view_kit::Kit;

use crate::app::App;
use crate::jobs::{Report, wait};
use crate::request::Request;

const TITLE: Phrase = Phrase::new("Расчёт запросов и модели", "Queries and model evaluation");
const SHOWN_ROWS: usize = 100;
const SHOWN_TEXT: usize = 120;

/// Что нужно сделать с книгой.
#[derive(Debug, Clone)]
pub(crate) enum Work {
    /// Готовая правка определений.
    Apply(Box<SheetsTransaction>),
    PickFile,
    PickFolder,
    TryQuery {
        name: String,
        text: String,
        step: Option<String>,
    },
    /// Сохраняет текст запроса и загружает ответ.
    LoadQuery {
        name: String,
        text: String,
    },
    RefreshQueries,
    RunDax(String),
    LoadDax {
        name: String,
        text: String,
    },
    Report {
        name: String,
        plan: Box<ro_model::Report>,
    },
    RefreshModel,
    /// Пустая сводная по модели на новом листе.
    AddPivot,
    /// Такая же сводная, как построил Excel по модели Power Pivot.
    CopyPivot(PivotId),
    /// Правки сводной по модели: меры могут считаться долго.
    EditPivot(PivotId, Vec<PivotEdit>),
}

impl Work {
    /// Раздел, который ждёт ответа.
    fn is_model(&self) -> bool {
        matches!(
            self,
            Self::RunDax(_)
                | Self::LoadDax { .. }
                | Self::Report { .. }
                | Self::RefreshModel
                | Self::AddPivot
                | Self::CopyPivot(_)
                | Self::EditPivot(..)
        )
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Task {
    document: DocumentId,
    revision: Revision,
    work: Work,
    allowed: Vec<Outside>,
    logins: Vec<Login>,
}

/// Начало ответа готовым текстом.
#[derive(Debug, Default)]
struct Shown {
    lines: Vec<Vec<String>>,
    /// Столбцы ответа: из них строятся следующие шаги.
    columns: Vec<steps::Column>,
    rows: usize,
    errors: usize,
    first_error: Option<String>,
    /// Таблицы базы данных: схема и имя. Их можно открыть из списка.
    tables: Vec<(String, String)>,
}

enum Outcome {
    Shown(Shown),
    Edit(Box<SheetsTransaction>, String),
    /// Имя и текст нового запроса и источник, который выбрал пользователь.
    Picked(String, String, Outside),
    Nothing,
}

pub(crate) struct Done {
    target: Target,
    task: Task,
    result: Result<Outcome, String>,
    asked: Vec<Outside>,
}

fn shown(grid: &QueryGrid, language: Language) -> Shown {
    let cut = |text: String| match text.char_indices().nth(SHOWN_TEXT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    };
    let mut lines = vec![grid.columns.iter().cloned().map(cut).collect()];
    for row in grid.rows.iter().take(SHOWN_ROWS) {
        let cells = row
            .iter()
            .map(|(value, look)| cut(look.format(language).render(value, language, false).text));
        lines.push(cells.collect());
    }
    Shown {
        columns: columns(grid),
        tables: database::tables_in(grid),
        lines,
        rows: grid.rows.len(),
        errors: grid.errors,
        first_error: grid.first_error.as_ref().map(|(row, column, message)| {
            tr!(
                language,
                "Строка {row}, столбец {column}: {message}",
                "Row {row}, column {column}: {message}"
            )
        }),
    }
}

/// Имена столбцов и общий тип их непустых значений.
fn columns(grid: &QueryGrid) -> Vec<steps::Column> {
    let kind = |value: &ro_calc::Value, look: &GridLook| match (value, look) {
        (ro_calc::Value::Number(_), GridLook::Date) => Some(ColumnType::Date),
        (ro_calc::Value::Number(_), GridLook::Moment) => Some(ColumnType::Moment),
        // Время и продолжительность числом в тексте M не записать.
        (ro_calc::Value::Number(_), GridLook::Time | GridLook::Duration) => None,
        (ro_calc::Value::Number(_), _) => Some(ColumnType::Number),
        (ro_calc::Value::Text(_), _) => Some(ColumnType::Text),
        (ro_calc::Value::Bool(_), _) => Some(ColumnType::Logical),
        _ => None,
    };
    let names = grid.columns.iter().enumerate();
    names
        .map(|(at, name)| {
            let cells = grid.rows.iter().filter_map(|row| row.get(at));
            let mut kinds = cells
                .filter(|(value, _)| *value != ro_calc::Value::Blank)
                .map(|(value, look)| kind(value, look));
            let first = kinds.next().flatten();
            steps::Column {
                name: name.clone(),
                kind: first.filter(|_| kinds.all(|own| own == first)),
            }
        })
        .collect()
}

fn placed(loaded: Loaded, language: Language) -> Outcome {
    let (rows, errors) = (loaded.rows, loaded.errors);
    let mut text = tr!(language, "Загружено строк: {rows}", "Rows loaded: {rows}");
    if errors > 0 {
        text.push_str(&tr!(
            language,
            ". Ячеек с ошибками: {errors}, на листе они пустые",
            ". Cells with errors: {errors}, they are blank on the sheet"
        ));
    }
    Outcome::Edit(Box::new(loaded.edit), text)
}

fn run(
    mut book: Workbook,
    work: &Work,
    access: &Access,
    language: Language,
) -> Result<Outcome, EditError> {
    let stop = || access.cancel.is_cancelled();
    Ok(match work {
        Work::TryQuery { name, text, step } => {
            let run = book.try_query(name, text, step.as_deref(), access, &stop)?;
            Outcome::Shown(shown(&run.grid, language))
        }
        Work::LoadQuery { name, text } => {
            let saved = book.set_query(name, text)?;
            for operation in &saved.operations {
                book.apply(operation)?;
            }
            let mut loaded = book.load_query(name, None, access, &stop)?;
            loaded.edit.operations.splice(0..0, saved.operations);
            placed(loaded, language)
        }
        Work::RefreshQueries => {
            let (edit, count) = book.refresh_queries(access, &stop)?;
            let text = tr!(
                language,
                "Обновлено запросов: {count}",
                "Queries refreshed: {count}"
            );
            Outcome::Edit(Box::new(edit), text)
        }
        Work::RunDax(text) => Outcome::Shown(shown(&book.run_dax(text, access, &stop)?, language)),
        Work::LoadDax { name, text } => {
            let grid = book.run_dax(text, access, &stop)?;
            placed(book.load_grid(&grid, name, name, &stop)?, language)
        }
        Work::Report { name, plan } => {
            placed(book.add_report(name, plan, access, &stop)?, language)
        }
        Work::RefreshModel => {
            let (edit, done) = book.refresh_model(access, &stop)?;
            Outcome::Edit(Box::new(edit), done.localize(language))
        }
        Work::AddPivot => {
            let read = read_model(&mut book, access, &stop)?;
            let spec = PivotSpec::default();
            let edit =
                book.add_pivot_until(PivotSource::Model, PivotPlace::NewSheet, &spec, &stop)?;
            let text = language.pick(
                "Сводная создана. Расставьте поля в разделе «Сводная таблица»",
                "The pivot table is ready. Place its fields in the Pivot table section",
            );
            joined(read, edit, text)
        }
        Work::CopyPivot(id) => {
            let mut done = Vec::new();
            if book.has_unused_power_pivot() {
                done = book.use_power_pivot()?.operations;
                for operation in &done {
                    book.apply(operation)?;
                }
            }
            done.extend(read_model(&mut book, access, &stop)?);
            let edit = book.copy_cube_pivot(*id, &stop)?;
            let text = language.pick(
                "Такая же сводная построена на новом листе. Исходная не изменилась",
                "The same pivot table is built on a new sheet. The original stays",
            );
            joined(done, edit, text)
        }
        Work::EditPivot(id, edits) => {
            let names = |book: &Workbook| -> Vec<String> {
                let own = book.pivot(*id).into_iter();
                own.flat_map(|(_, own)| own.fields.iter().map(|field| field.name.clone()))
                    .collect()
            };
            let before = names(&book);
            let read = read_model(&mut book, access, &stop)?;
            // Номера полей в правках относятся к прежнему составу.
            if names(&book) != before {
                let text = language.pick(
                    "Поля модели изменились. Сводная обновлена, повторите правку",
                    "The model fields have changed. The pivot table is refreshed, repeat the edit",
                );
                let label = Phrase::new("Обновление модели", "Refresh the model");
                let edit = SheetsTransaction::new(label, read);
                return Ok(Outcome::Edit(Box::new(edit), text.to_owned()));
            }
            joined(read, book.edit_pivot_until(*id, edits, &stop)?, "")
        }
        Work::Apply(_) | Work::PickFile | Work::PickFolder => Outcome::Nothing,
    })
}

/// Читает модель, если её данных ещё нет в памяти, и возвращает сделанные
/// правки.
fn read_model(
    book: &mut Workbook,
    access: &Access,
    stop: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<Operation>, EditError> {
    if book.has_model_data() {
        return Ok(Vec::new());
    }
    let (edit, _) = book.refresh_model(access, stop)?;
    for operation in &edit.operations {
        book.apply(operation)?;
    }
    Ok(edit.operations)
}

/// Чтение модели и правка сводной одним шагом отмены.
fn joined(read: Vec<Operation>, mut edit: SheetsTransaction, text: &str) -> Outcome {
    edit.operations.splice(0..0, read);
    Outcome::Edit(Box::new(edit), text.to_owned())
}

impl App {
    pub(crate) fn analyze(&mut self, task: Task) {
        let language = self.window.language;
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Sheets(opened) = &tab.document else {
            return;
        };
        let target = tab.target();
        if target.document != task.document || target.revision != task.revision {
            self.complain(language.pick(
                "Книга изменилась. Повторите расчёт.",
                "The workbook changed. Calculate again.",
            ));
            return;
        }
        if let Work::Apply(edit) = task.work {
            self.sheet_edited(&target, Ok(edit));
            return;
        }
        if matches!(task.work, Work::PickFile) {
            let dialog = AsyncFileDialog::new()
                .set_title(language.pick("Файл с данными", "Data file"))
                .add_filter(
                    language.pick("Данные", "Data"),
                    &[
                        "csv", "txt", "tsv", "json", "xlsx", "xlsm", "xls", "xlsb", "ods", "pdf",
                        "htm", "html",
                    ],
                );
            let picked = dialog.pick_file();
            self.jobs.start(TITLE, None, move || {
                let result = match wait(picked) {
                    Some(file) => {
                        let path = file.path().to_owned();
                        access::query_over(&path, language)
                            .map(|(name, text)| Outcome::Picked(name, text, Outside::File(path)))
                    }
                    None => Ok(Outcome::Nothing),
                };
                Report::Analyzed(Box::new(Done {
                    target,
                    task,
                    result,
                    asked: Vec::new(),
                }))
            });
            return;
        }
        if matches!(task.work, Work::PickFolder) {
            let title = language.pick("Папка с данными", "Data folder");
            let picked = AsyncFileDialog::new().set_title(title).pick_folder();
            self.jobs.start(TITLE, None, move || {
                let result = match wait(picked) {
                    Some(folder) => {
                        let path = folder.path().to_owned();
                        access::query_over_folder(&path, language)
                            .map(|(name, text)| Outcome::Picked(name, text, Outside::Folder(path)))
                    }
                    None => Ok(Outcome::Nothing),
                };
                Report::Analyzed(Box::new(Done {
                    target,
                    task,
                    result,
                    asked: Vec::new(),
                }))
            });
            return;
        }
        let book = opened.session.model().clone();
        let cancel = Cancel::new();
        let access = Access {
            allowed: task.allowed.clone(),
            asked: Mutex::default(),
            options: self.options(),
            cancel: cancel.clone(),
            bases: Bases::new(task.logins.clone()),
        };
        self.jobs.start(TITLE, Some(cancel), move || {
            let result = run(book, &task.work, &access, language);
            let asked = access.asked.into_inner();
            Report::Analyzed(Box::new(Done {
                target,
                task,
                result: result.map_err(|error| error.localize(language)),
                asked: asked.unwrap_or_else(PoisonError::into_inner),
            }))
        });
    }

    pub(crate) fn analyzed(&mut self, ctx: &egui::Context, done: Done) {
        let Some((target, edit, text)) = self.inspector.analyzed(done) else {
            return;
        };
        self.sheet_edited(&target, Ok(edit));
        if !text.is_empty() {
            self.say(ctx, text);
        }
    }
}

/// Общее состояние обоих разделов.
#[derive(Default)]
pub(crate) struct Panel {
    document: Option<DocumentId>,
    /// Источники, которые пользователь разрешил этой книге. Не сохраняются.
    allowed: Vec<Outside>,
    /// Входы в базы данных этой книги. Тоже не сохраняются.
    logins: Vec<Login>,
    entry: database::Entry,
    asked: Vec<Outside>,
    pending: Option<Task>,
    /// Последний расчёт: его повторяет разрешение источника.
    last: Option<Task>,
    shown: Option<Shown>,
    problem: Option<String>,
    /// Сколько кадров подряд прокручивать к новому ответу, если он ниже края
    /// панели. Таблица узнаёт свою высоту не сразу.
    scrolls: u8,
    queries: queries::Form,
    model: model::Form,
    /// Какой раздел открыть по команде: `true` — модель.
    wanted: Option<bool>,
}

impl Panel {
    pub(crate) fn open(&mut self, is_model: bool) {
        self.wanted = Some(is_model);
    }

    /// Раздел просили открыть. Заголовок прокручивается в видимую часть.
    fn header(
        &mut self,
        ui: &mut Ui,
        title: &str,
        id: &str,
        is_model: bool,
        content: impl FnOnce(&mut Self, &mut Ui),
    ) {
        let is_asked = self.wanted == Some(is_model);
        if is_asked {
            self.wanted = None;
        }
        let header = egui::CollapsingHeader::new(title)
            .id_salt(id)
            .open(is_asked.then_some(true))
            .show(ui, |ui| content(self, ui));
        if is_asked {
            header.header_response.request_focus();
            header.header_response.scroll_to_me(Some(egui::Align::TOP));
        }
    }

    pub(crate) fn job_failed(&mut self, title: Phrase) {
        if title == TITLE {
            self.pending = None;
        }
    }

    /// Принимает ответ. Готовую правку возвращает окну.
    pub(crate) fn receive(
        &mut self,
        done: Done,
    ) -> Option<(Target, Box<SheetsTransaction>, String)> {
        if self.document != Some(done.target.document) || self.pending.is_none() {
            return None;
        }
        self.pending = None;
        self.scrolls = 3;
        self.asked = done.asked;
        self.shown = None;
        self.problem = None;
        let is_load = matches!(done.task.work, Work::LoadQuery { .. });
        self.last = Some(done.task);
        match done.result {
            Ok(Outcome::Shown(shown)) => {
                // Новый шаг встаёт после показанного, столбцы нужны от него.
                if let Some(Work::TryQuery { .. }) = self.last.as_ref().map(|task| &task.work) {
                    self.queries.builder.columns(shown.columns.clone());
                }
                self.shown = Some(shown);
            }
            Ok(Outcome::Picked(name, text, source)) => {
                self.allowed.push(source);
                self.queries.start(name, text);
                self.last = None;
            }
            Ok(Outcome::Edit(edit, text)) => {
                if is_load {
                    self.queries.saved();
                }
                return Some((done.target, edit, text));
            }
            Ok(Outcome::Nothing) => self.last = None,
            // Вопрос о доступе понятнее повтора той же ошибки.
            Err(_) if !self.asked.is_empty() => {}
            Err(reason) => self.problem = Some(reason),
        }
        None
    }

    fn task(&self, session: &SheetsSession, work: Work) -> Task {
        Task {
            document: session.id(),
            revision: session.revision(),
            work,
            allowed: self.allowed.clone(),
            logins: self.logins.clone(),
        }
    }

    fn start(&mut self, task: Task, output: &mut Vec<Request>) {
        if !matches!(task.work, Work::Apply(_)) {
            self.pending = Some(task.clone());
        }
        self.shown = None;
        self.problem = None;
        self.asked.clear();
        output.push(Request::Analyze(Box::new(task)));
    }

    /// Расставляет поля сводной по модели. Обновление читает источники заново.
    pub(super) fn edit_pivot(
        &mut self,
        session: &SheetsSession,
        pivot: PivotId,
        edits: Vec<PivotEdit>,
        output: &mut Vec<Request>,
    ) {
        if self.pending.is_some() || edits.is_empty() {
            return;
        }
        self.model.is_active = true;
        let work = match edits.as_slice() {
            [PivotEdit::Refresh] => Work::RefreshModel,
            _ => Work::EditPivot(pivot, edits),
        };
        let task = self.task(session, work);
        self.start(task, output);
    }

    /// Строит такую же сводную по модели RustOffice.
    pub(super) fn copy_pivot(
        &mut self,
        session: &SheetsSession,
        pivot: PivotId,
        output: &mut Vec<Request>,
    ) {
        if self.pending.is_none() {
            self.model.is_active = true;
            let task = self.task(session, Work::CopyPivot(pivot));
            self.start(task, output);
        }
    }

    /// Ход расчёта сводной по модели, вопрос о доступе или ошибка.
    pub(super) fn pivot_answer(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &SheetsSession,
        output: &mut Vec<Request>,
    ) {
        ui.push_id("pivot answer", |ui| {
            self.answer(ui, kit, session, true, output)
        });
    }

    /// Правка определений без расчёта.
    fn apply(
        &mut self,
        session: &SheetsSession,
        edit: Result<SheetsTransaction, EditError>,
        language: Language,
        output: &mut Vec<Request>,
    ) -> bool {
        match edit {
            Ok(edit) => {
                let task = self.task(session, Work::Apply(Box::new(edit)));
                self.start(task, output);
                true
            }
            Err(error) => {
                self.problem = Some(error.localize(language));
                self.last = None;
                false
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &SheetsSession,
        output: &mut Vec<Request>,
    ) {
        if self.document != Some(session.id()) {
            *self = Self {
                document: Some(session.id()),
                wanted: self.wanted,
                ..Self::default()
            };
        }
        queries::show(self, ui, kit, session, output);
        model::show(self, ui, kit, session, output);
    }

    /// Ход расчёта, вопрос о доступе, ошибка и начало ответа. Показывается в
    /// том разделе, который начал расчёт.
    fn answer(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &SheetsSession,
        is_model: bool,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        if let Some(task) = &self.pending {
            if task.work.is_model() == is_model {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(language.pick("Считаю…", "Calculating…"));
                });
            }
            return;
        }
        // Ошибка определения относится к разделу, где нажали кнопку.
        let own = match &self.last {
            Some(task) => task.work.is_model() == is_model,
            None => self.model.is_active == is_model,
        };
        if !own {
            return;
        }
        let mut agreed = None;
        let mut entered = None;
        let top = ui.cursor().top();
        for (at, wanted) in self.asked.iter().enumerate() {
            ui.push_id(("source", at), |ui| {
                if let Outside::Database(place) = wanted {
                    // Поля входа одни, поэтому базы спрашиваются по очереди.
                    if at == 0 {
                        entered = database::ask(ui, kit, place, &mut self.entry);
                    }
                    return;
                }
                ui.label(wanted.question(language));
                if ui
                    .button(language.pick("Разрешить и повторить", "Allow and repeat"))
                    .clicked()
                {
                    agreed = Some(wanted.clone());
                }
            });
        }
        if (agreed.is_some() || entered.is_some())
            && let Some(last) = self.last.take()
        {
            self.allowed.extend(agreed);
            if let Some(login) = entered {
                let place = |own: &Login| (own.host.clone(), own.port, own.database.clone());
                self.logins.retain(|own| place(own) != place(&login));
                self.logins.push(login);
            }
            let task = self.task(session, last.work);
            self.start(task, output);
            return;
        }
        if let Some(problem) = &self.problem {
            ui.label(RichText::new(problem).color(kit.colors.error));
        }
        let has_answer = self.shown.is_some() || self.problem.is_some() || !self.asked.is_empty();
        let mut opened = None;
        if let Some(shown) = &self.shown {
            opened = database::choose(ui, language, &shown.tables);
            preview(ui, kit, shown);
        }
        if self.scrolls > 0 && has_answer {
            self.scrolls -= 1;
            ui.ctx().request_repaint();
            let area =
                egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
            ui.scroll_to_rect(area, None);
        }
        if let Some((schema, item)) = opened
            && let Some(last) = self.last.take()
        {
            let (name, text) = self.queries.open_table(&schema, &item, language);
            let work = match last.work {
                Work::TryQuery { .. } => Work::TryQuery {
                    name,
                    text,
                    step: None,
                },
                other => other,
            };
            let task = self.task(session, work);
            self.start(task, output);
        }
    }
}

fn preview(ui: &mut Ui, kit: &Kit, shown: &Shown) {
    let language = kit.language;
    let (rows, errors) = (shown.rows, shown.errors);
    let mut text = tr!(language, "Строк: {rows}", "Rows: {rows}");
    if rows > SHOWN_ROWS {
        text.push_str(&tr!(
            language,
            ", показаны первые {SHOWN_ROWS}",
            ", showing the first {SHOWN_ROWS}"
        ));
    }
    ui.label(text);
    if errors > 0 {
        let text = tr!(
            language,
            "Ячеек с ошибками: {errors}",
            "Cells with errors: {errors}"
        );
        let label = ui.label(RichText::new(text).color(kit.colors.error));
        if let Some(first) = &shown.first_error {
            label.on_hover_text(first);
            ui.small(first);
        }
    }
    egui::ScrollArea::both()
        .id_salt("analysis answer")
        .max_height(220.0)
        // Иначе у нижнего края панели остаётся полторы строки.
        .min_scrolled_height(220.0)
        .show(ui, |ui| {
            egui::Grid::new("analysis rows")
                .striped(true)
                .max_col_width(150.0)
                .show(ui, |ui| {
                    for (index, line) in shown.lines.iter().enumerate() {
                        for cell in line {
                            let text = RichText::new(cell);
                            let text = if index == 0 { text.strong() } else { text };
                            ui.add(egui::Label::new(text).truncate());
                        }
                        ui.end_row();
                    }
                });
        });
}
