//! Свойства ячейки: значение, формула и зависимости.

pub(crate) mod analysis;
mod charts;
mod comments;
mod draft;
mod fields;
mod figures;
mod filter;
mod form;
mod format;
mod link;
mod pictures;
mod pivot;
mod pivot_field;
mod pivot_join;
mod pivot_rule;
pub(crate) mod print;
mod protection;
mod rules;
mod slicers;
mod sources;
mod table;
pub(crate) mod transform;
mod validation;
mod what_if;

use egui::{RichText, Ui};
use ro_calc::{Area, CalculationState, CellKey, ErrorKind, Value};
use ro_i18n::{Language, tr};
use ro_sheets::SheetsSession;
use ro_shell::Jump;
use ro_view_kit::Kit;

use super::{grid, heading, row};
use crate::request::Request;
pub use comments::show as comments;

/// Правила, которые сейчас заполняют в панели.
#[derive(Default)]
pub struct State {
    rules: rules::Rules,
    validation: validation::Panel,
    filter: filter::Panel,
    link: link::Panel,
    table: table::Panel,
    pivot: pivot::Panel,
    print: print::Panel,
    protection: protection::Panel,
    what_if: what_if::Panel,
    sources: sources::Panel,
    pub(super) transform: transform::Panel,
    pub(super) analysis: analysis::Panel,
}

impl State {
    /// Просит открыть условие отбора для столбца активной ячейки.
    pub fn filter_rule(&mut self) {
        self.filter.wants_form = true;
    }

    pub fn what_if(&mut self) {
        self.what_if.open();
    }

    pub fn external_data(&mut self) {
        self.sources.open();
    }

    pub fn protect_sheet(&mut self) {
        self.protection.wants_focus = true;
    }

    /// Ставит курсор в поле с адресом ссылки.
    pub fn edit_link(&mut self) {
        self.link.wants_focus = true;
    }
}

/// Что выбрано в сетке поверх ячеек.
#[derive(Default, Clone, Copy)]
pub struct Picked {
    pub chart: Option<ro_sheets::ChartId>,
    pub figure: Option<ro_sheets::FigureId>,
    pub slicer: Option<ro_sheets::SlicerId>,
}

/// Длинный список ссылок ничего не объясняет.
const MAX_LINKS: usize = 12;

pub fn show(
    ui: &mut Ui,
    kit: &Kit,
    (session, picked): (&SheetsSession, Picked),
    state: &mut State,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let book = session.model();
    let key = session.selection().key();
    if picked.figure.is_some() {
        figures::show(ui, kit, session, picked.figure, output);
    }
    if picked.chart.is_some() {
        // Выбранная диаграмма важнее ячейки под ней.
        charts::show(ui, kit, session, picked.chart, output);
    }
    if picked.slicer.is_some() {
        slicers::show(ui, kit, session, picked.slicer, output);
    }
    let view = book.book.view(key);
    heading(ui, language.pick("Ячейка", "Cell"));
    grid(ui, "cell", |ui| {
        row(ui, language.pick("Адрес", "Address"), &book.address(key));
        let shown = book.shown(key, language).text;
        if !shown.is_empty() {
            row(ui, language.pick("Показано", "Shown"), &shorten(&shown));
        }
        row(
            ui,
            language.pick("Тип", "Type"),
            kind(&view.value, language),
        );
        if let Some(formula) = book.visible_formula(key, language) {
            row(ui, language.pick("Формула", "Formula"), &shorten(&formula));
        }
        if let Some(reading) = book.book.reading(key) {
            row(ui, language.pick("Чтение", "Reading"), &shorten(reading));
        }
        if let Some(source) = view.spilled_from {
            let name = language.pick("Результат из", "Spilled from");
            row(ui, name, &source.to_string());
        }
        let format = book.format(key);
        let name = language.pick("Код формата", "Format code");
        row(ui, name, format.number.code());
    });
    if let Value::Error(error) = view.value {
        let reason = RichText::new(explain(error, language)).color(kit.colors.error);
        ui.add(egui::Label::new(reason).wrap());
    }
    let warning = match &view.state {
        CalculationState::Current => None,
        CalculationState::Stale => Some(
            language
                .pick(
                    "Значение взято из файла и ещё не пересчитано.",
                    "The value comes from the file and is not recalculated yet.",
                )
                .to_owned(),
        ),
        CalculationState::Circular => Some(
            language
                .pick(
                    "Формула ссылается сама на себя.",
                    "The formula refers to itself.",
                )
                .to_owned(),
        ),
        CalculationState::Unsupported(name) => Some(tr!(
            language,
            "«{name}» пока не вычисляется. Показано значение из файла.",
            "“{name}” is not calculated yet. The value comes from the file."
        )),
    };
    if let Some(text) = warning {
        let text = RichText::new(text).color(kit.colors.warning);
        ui.add(egui::Label::new(text).wrap());
    }
    if let Some(rich) = book.book.rich(key) {
        fields::show(ui, language, rich);
    }
    format::show(ui, kit, session, output);
    table::show(ui, kit, session, &mut state.table, output);
    let panels = (&mut state.pivot, &mut state.analysis);
    pivot::show(ui, kit, session, panels, output);
    link::show(ui, kit, session, &mut state.link, output);
    filter::show(ui, kit, session, &mut state.filter, output);
    validation::show(ui, kit, session, &mut state.validation, output);
    rules::show(ui, kit, session, &mut state.rules, output);
    if picked.slicer.is_none() {
        slicers::show(ui, kit, session, None, output);
    }
    if picked.figure.is_none() {
        figures::show(ui, kit, session, None, output);
    }
    if picked.chart.is_none() {
        charts::show(ui, kit, session, None, output);
    }
    pictures::show(ui, kit, session, output);
    what_if::show(ui, kit, session, &mut state.what_if, output);
    sources::show(ui, kit, session, &mut state.sources, output);
    state.analysis.show(ui, kit, session, output);
    state.transform.show(ui, kit.language, session, output);
    print::show(ui, kit, session, &mut state.print, output);
    protection::show(ui, kit, session, &mut state.protection, output);
    let sources = book.book.precedents_of(key);
    let sources: Vec<Area> = sources.to_vec();
    let title = language.pick("Откуда берутся данные", "Depends on");
    links(ui, kit, title, &sources, key, session, output);
    let readers = book.book.dependents_of(key);
    let readers: Vec<Area> = readers
        .iter()
        .map(|key| Area::new(key.sheet, ro_calc::Range::new(key.cell, key.cell)))
        .collect();
    let title = language.pick("Где используется", "Used by");
    links(ui, kit, title, &readers, key, session, output);
}

fn links(
    ui: &mut Ui,
    kit: &Kit,
    title: &str,
    areas: &[Area],
    from: CellKey,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    if areas.is_empty() {
        return;
    }
    heading(ui, title);
    ui.horizontal_wrapped(|ui| {
        for area in areas.iter().take(MAX_LINKS) {
            let name = match area.sheet == from.sheet {
                true => area.range.to_string(),
                false => {
                    let start = CellKey::new(area.sheet, area.range.start);
                    let address = session.model().address(start);
                    let sheet = address.split('!').next().unwrap_or_default();
                    format!("{sheet}!{}", area.range)
                }
            };
            if ui.link(name).clicked() {
                let start = CellKey::new(area.sheet, area.range.start);
                output.push(Request::Jump(Jump::Cell(start)));
            }
        }
        if let Some(more) = areas.len().checked_sub(MAX_LINKS).filter(|more| *more > 0) {
            let language = kit.language;
            ui.weak(tr!(language, "и ещё {more}", "and {more} more"));
        }
    });
}

fn shorten(text: &str) -> String {
    const LIMIT: usize = 300;
    match text.char_indices().nth(LIMIT) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

fn kind(value: &Value, language: Language) -> &'static str {
    match value {
        Value::Blank => language.pick("Пусто", "Empty"),
        Value::Number(_) => language.pick("Число", "Number"),
        Value::Text(_) => language.pick("Текст", "Text"),
        Value::Bool(_) => language.pick("Логическое", "Logical"),
        Value::Error(_) => language.pick("Ошибка", "Error"),
        _ => language.pick("Массив", "Array"),
    }
}

fn explain(error: ErrorKind, language: Language) -> &'static str {
    let (russian, english) = match error {
        ErrorKind::Null => ("Диапазоны не пересекаются.", "The ranges do not intersect."),
        ErrorKind::Div0 => (
            "Деление на ноль или на пустую ячейку.",
            "Division by zero or by an empty cell.",
        ),
        ErrorKind::Value => (
            "Значение не того типа, например текст вместо числа.",
            "A value has the wrong type, for example text instead of a number.",
        ),
        ErrorKind::Ref => (
            "Ссылка на удалённую или несуществующую ячейку.",
            "A reference points to a cell that does not exist.",
        ),
        ErrorKind::Name => (
            "Неизвестное имя функции или диапазона.",
            "Unknown function or range name.",
        ),
        ErrorKind::Num => (
            "Число вне допустимых пределов.",
            "A number is out of the allowed range.",
        ),
        ErrorKind::Na => ("Значение не найдено.", "The value was not found."),
        ErrorKind::Spill => (
            "Результату не хватает пустых ячеек.",
            "There are not enough empty cells for the result.",
        ),
        ErrorKind::Calc => (
            "Формула не может вернуть такой массив.",
            "The formula cannot return such an array.",
        ),
        ErrorKind::GettingData | ErrorKind::Connect | ErrorKind::Blocked => (
            "Нужны внешние данные. Программа их не запрашивает.",
            "External data is required. The program does not request it.",
        ),
        ErrorKind::Unknown | ErrorKind::Field => (
            "Тип данных не поддерживается.",
            "The data type is not supported.",
        ),
    };
    language.pick(russian, english)
}
