//! Команды сводных таблиц: создать, расставить поля, отобрать, обновить.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_calc::{BookError, Cell, CellKey, Range, SheetId, Value};
use ro_i18n::{Language, Phrase};

use super::arrange::Placed;
use super::formula;
use super::group::{DatePart, NOT_VALUE};
use super::model::{ONLY_VALUE, PivotData};
use super::records::Key;
use super::{
    PivotBase, PivotCaptions, PivotField, PivotForm, PivotId, PivotItem, PivotOrder, PivotRule,
    PivotShow, PivotSource, PivotTable, PivotTotal, PivotValue,
};
use crate::analysis::mark;
use crate::commands::MAX_CELLS;
use crate::{
    Content, EditError, HorizontalAlign, NumberFormat, Operation, Selection, SheetsTransaction,
    StyleId, VerticalAlign, Workbook,
};

const NEW: Phrase = Phrase::new("Новая сводная таблица", "New pivot table");
const CHANGE: Phrase = Phrase::new("Сводная таблица", "Pivot table");
const REFRESH: Phrase = Phrase::new("Обновление сводных", "Refresh pivot tables");
const REMOVE: Phrase = Phrase::new("Удаление сводной", "Remove pivot table");

const NO_PIVOT: Phrase = Phrase::new("такой сводной таблицы нет", "there is no such pivot table");
const NO_FIELD: Phrase = Phrase::new(
    "в источнике сводной нет столбца с таким именем",
    "the pivot source has no column with this name",
);
const NO_ITEM: Phrase = Phrase::new(
    "у поля сводной нет такого значения",
    "the pivot field has no such item",
);
const ALL_HIDDEN: Phrase = Phrase::new(
    "хотя бы одно значение поля должно остаться видимым",
    "at least one item of the field has to stay visible",
);
const OCCUPIED: Phrase = Phrase::new(
    "сводная таблица заняла бы заполненные ячейки, освободите место или выберите другое",
    "the pivot table would cover filled cells, make room or choose another place",
);
const OTHER_SOURCE: Phrase = Phrase::new(
    "у сводной по модели и сводной по листу разные поля, постройте новую",
    "a model pivot table and a sheet pivot table have different fields, build a new one",
);
const NO_BASE: Phrase = Phrase::new(
    "выберите поле, с группами которого сравнивается значение",
    "choose the field whose groups the value is compared with",
);
const MODEL_TOTALS: Phrase = Phrase::new(
    "итоги групп в сводной по модели считают её меры, другую функцию им не задать",
    "the measures of the model compute the group totals, another function does not apply",
);
const NAME_TAKEN: Phrase = Phrase::new(
    "имя сводной или её значения пустое либо уже занято",
    "the name of the pivot table or of its value is empty or already taken",
);
const TWICE: Phrase = Phrase::new(
    "поле стоит сразу на двух осях сводной",
    "a field is on two axes of the pivot table at once",
);
const SHARED: Phrase = Phrase::new(
    "сводная с общими данными, которую RustOffice не умеет обновлять",
    "a pivot table on the same data that RustOffice cannot refresh",
);

/// Где строить новую сводную.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotPlace {
    NewSheet,
    Cell(CellKey),
}

/// Значение, заданное именами. Без функции числа складываются, а остальное
/// считается.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotValueSpec {
    pub field: String,
    pub total: Option<PivotTotal>,
    pub show: PivotShow,
    pub base: Option<PivotBase>,
    pub name: Option<String>,
    pub number: Option<NumberFormat>,
}

/// Устройство новой сводной. Поля названы заголовками источника.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotSpec {
    pub name: Option<String>,
    pub rows: Vec<String>,
    pub columns: Vec<String>,
    pub pages: Vec<String>,
    pub values: Vec<PivotValueSpec>,
    pub values_on_rows: bool,
    pub form: PivotForm,
}

/// Правка сводной. Номера полей и значений относятся к её состоянию до правки.
#[derive(Debug, Clone, PartialEq)]
pub enum PivotEdit {
    Refresh,
    Rename(String),
    Axes {
        rows: Vec<usize>,
        columns: Vec<usize>,
        pages: Vec<usize>,
    },
    Values(Vec<PivotValue>),
    /// Несколько значений стоят друг под другом, а не рядом.
    ValuesOnRows(bool),
    /// Скрытые значения поля целиком.
    Hide {
        field: usize,
        hidden: Vec<usize>,
    },
    /// Показанные значения поля целиком. Чужие значения пропускаются.
    Show {
        field: usize,
        values: Vec<Value>,
    },
    /// Поле получило срез или осталось без него.
    Slicer(usize, bool),
    /// Значения с отбором из другой сводной с теми же данными.
    Items {
        field: usize,
        items: Vec<PivotItem>,
    },
    Collapse {
        field: usize,
        item: usize,
        is_collapsed: bool,
    },
    Order {
        field: usize,
        order: PivotOrder,
    },
    Subtotal(usize, bool),
    /// Отбор групп по условию. `None` снимает его.
    Rule {
        field: usize,
        rule: Option<PivotRule>,
    },
    /// Свои функции итогов групп. Пустой список возвращает обычный итог.
    Subtotals {
        field: usize,
        totals: Vec<PivotTotal>,
    },
    /// Части столбца с датами: от годов до секунд. Пустой список снимает
    /// группировку.
    Group {
        field: usize,
        parts: Vec<DatePart>,
    },
    /// Собирает значения поля или его группы в одну группу. Без имени она
    /// получает номер.
    Join {
        field: usize,
        items: Vec<Value>,
        name: Option<String>,
    },
    /// Разбирает группы, в которых стоят эти значения. Пустой список — все.
    Release {
        field: usize,
        items: Vec<Value>,
    },
    /// Диапазоны чисел столбца или группы по несколько дней: начало, конец и шаг. Без начала и конца они
    /// берутся по данным, `None` снимает диапазоны.
    Ranges {
        field: usize,
        steps: Option<(Option<f64>, Option<f64>, f64)>,
    },
    /// Вычисляемое поле. Без формулы оно убирается.
    Formula {
        name: String,
        formula: Option<String>,
        /// На каком языке записаны функции и числа.
        language: Language,
    },
    RowTotals(bool),
    /// Итоги групп строк стоят под группами, а не в их заголовках.
    SubtotalsBelow(bool),
    /// Что стоит на месте пустых итогов. `None` оставляет их пустыми.
    Blank(Option<String>),
    /// Заголовки и подписи общих итогов.
    Captions(PivotCaptions),
    /// Подписи групп занимают объединённые ячейки.
    MergeLabels(bool),
    /// Подписи внешних групп повторяются в каждой строке.
    RepeatLabels(bool),
    ColumnTotals(bool),
    Form(PivotForm),
    Style(Option<String>),
    Source(PivotSource),
}

impl PivotTable {
    /// Меняет описание. Готовая область обновится при расстановке.
    fn change(&mut self, edit: &PivotEdit, language: Language) -> Result<(), EditError> {
        let count = self.fields.len();
        let is_field = |field: &usize| *field < count;
        match edit {
            PivotEdit::Refresh => {}
            PivotEdit::Rename(name) => self.name = name.trim().to_owned(),
            PivotEdit::Axes {
                rows,
                columns,
                pages,
            } => {
                let mut seen = HashSet::new();
                for field in rows.iter().chain(columns).chain(pages) {
                    if !is_field(field) {
                        return Err(EditError::Rule(NO_FIELD));
                    }
                    if self.fields[*field].is_measure {
                        return Err(EditError::Rule(ONLY_VALUE));
                    }
                    if self.fields[*field].formula.is_some() {
                        return Err(EditError::Rule(formula::ONLY_VALUE));
                    }
                    if !seen.insert(*field) {
                        return Err(EditError::Rule(TWICE));
                    }
                }
                self.rows.clone_from(rows);
                self.columns.clone_from(columns);
                self.pages.clone_from(pages);
            }
            PivotEdit::Values(values) => {
                if !values.iter().map(|value| &value.field).all(is_field) {
                    return Err(EditError::Rule(NO_FIELD));
                }
                let mut fields = values.iter().map(|value| &self.fields[value.field]);
                if fields.any(PivotField::is_derived) {
                    return Err(EditError::Rule(NOT_VALUE));
                }
                let known = |base: &PivotBase| self.field(&base.field).is_some();
                let is_ready = |value: &PivotValue| {
                    !value.show.needs_base() || value.base.as_ref().is_some_and(known)
                };
                if !values.iter().all(is_ready) {
                    return Err(EditError::Rule(NO_BASE));
                }
                let old = std::mem::replace(&mut self.values, values.clone());
                let is_edit = old.len() == values.len();
                self.follow_values(|at| {
                    let name = &old.get(at)?.name;
                    let known = values.iter().position(|own| own.name == *name);
                    // Значение могли просто переименовать.
                    known.or_else(|| is_edit.then_some(at))
                });
            }
            PivotEdit::ValuesOnRows(on) => self.values_on_rows = *on,
            PivotEdit::Hide { field, hidden } => {
                let field = self.own_field(*field)?;
                if hidden.iter().any(|item| *item >= field.items.len()) {
                    return Err(EditError::Rule(NO_ITEM));
                }
                for (index, item) in field.items.iter_mut().enumerate() {
                    item.is_hidden = hidden.contains(&index);
                }
                if field.items.iter().all(|item| item.is_hidden) {
                    return Err(EditError::Rule(ALL_HIDDEN));
                }
            }
            PivotEdit::Show { field, values } => {
                let field = self.own_field(*field)?;
                let shown: HashSet<Key> = values.iter().map(Key::new).collect();
                for item in &mut field.items {
                    item.is_hidden = !shown.contains(&Key::new(&item.value));
                }
                if field.items.iter().all(|item| item.is_hidden) {
                    return Err(EditError::Rule(ALL_HIDDEN));
                }
            }
            PivotEdit::Slicer(field, is_sliced) => self.own_field(*field)?.is_sliced = *is_sliced,
            PivotEdit::Items { field, items } => {
                self.own_field(*field)?.items.clone_from(items);
            }
            PivotEdit::Collapse {
                field,
                item,
                is_collapsed,
            } => {
                let item = self.own_field(*field)?.items.get_mut(*item);
                item.ok_or(EditError::Rule(NO_ITEM))?.is_collapsed = *is_collapsed;
            }
            PivotEdit::Order { field, order } => self.own_field(*field)?.order = *order,
            PivotEdit::Rule { field, rule } => {
                let values = self.values.len();
                let field = self.own_field(*field)?;
                if let Some(rule) = rule {
                    rule.check(field, values)?;
                }
                field.rule.clone_from(rule);
            }
            PivotEdit::Subtotal(field, shown) => self.own_field(*field)?.has_subtotal = *shown,
            PivotEdit::Subtotals { field, totals } => {
                if self.source == PivotSource::Model && !totals.is_empty() {
                    return Err(EditError::Rule(MODEL_TOTALS));
                }
                self.own_field(*field)?.set_subtotals(totals);
            }
            PivotEdit::Group { field, parts } => {
                self.own_field(*field)?;
                self.group(*field, parts, language)?;
            }
            PivotEdit::Join { field, items, name } => {
                self.own_field(*field)?;
                self.join(*field, items, name.as_deref(), language)?;
            }
            PivotEdit::Release { field, items } => {
                self.own_field(*field)?;
                self.release(*field, items)?;
            }
            PivotEdit::Ranges { field, steps } => {
                self.own_field(*field)?;
                let records = self.records.clone();
                self.split(*field, records.as_deref(), *steps)?;
            }
            PivotEdit::Formula {
                name,
                formula,
                language,
            } => {
                self.calculate(name, formula.as_deref(), *language)?;
            }
            PivotEdit::RowTotals(shown) => self.row_totals = *shown,
            PivotEdit::SubtotalsBelow(on) => {
                for field in &mut self.fields {
                    field.subtotal_below = *on;
                }
            }
            PivotEdit::Blank(text) => {
                let text = text.as_deref().map(str::trim).filter(|own| !own.is_empty());
                self.captions.blank = text.map(str::to_owned);
            }
            PivotEdit::Captions(own) => self.captions = own.clone(),
            PivotEdit::MergeLabels(on) => self.merges_labels = *on,
            PivotEdit::RepeatLabels(on) => {
                for field in &mut self.fields {
                    field.repeats_label = *on;
                }
            }
            PivotEdit::ColumnTotals(shown) => self.column_totals = *shown,
            PivotEdit::Form(form) => self.form = *form,
            PivotEdit::Style(style) => self.style.clone_from(style),
            PivotEdit::Source(source) => {
                let is_model = |own: &PivotSource| *own == PivotSource::Model;
                if is_model(source) != is_model(&self.source) {
                    return Err(EditError::Rule(OTHER_SOURCE));
                }
                self.source = source.clone();
            }
        }
        Ok(())
    }

    fn own_field(&mut self, field: usize) -> Result<&mut PivotField, EditError> {
        self.fields.get_mut(field).ok_or(EditError::Rule(NO_FIELD))
    }

    /// Имена значений не повторяются и не совпадают с именами полей. Пробел по
    /// краям делает имя другим: так в Excel значение называют именем поля.
    fn check_names(&self) -> Result<(), EditError> {
        let mut used: HashSet<String> = self
            .fields
            .iter()
            .map(|field| field.name.to_lowercase())
            .collect();
        for value in &self.values {
            let name = &value.name;
            if name.trim().is_empty() || !used.insert(name.to_lowercase()) {
                return Err(EditError::Rule(NAME_TAKEN));
            }
        }
        match self.name.is_empty() {
            true => Err(EditError::Rule(NAME_TAKEN)),
            false => Ok(()),
        }
    }
}

impl Workbook {
    /// Источник по выделению: таблица Excel, диапазон или заполненная область
    /// вокруг одной ячейки.
    pub fn pivot_source_at(&self, sheet: SheetId, range: Range) -> PivotSource {
        if let Some(own) = self.table_at(CellKey::new(sheet, range.start))
            && (range.is_single() || range == own.table.range)
        {
            return PivotSource::Table(own.table.name);
        }
        let data = self.book.sheet(sheet).filter(|_| range.is_single());
        let range = data.map_or(range, |data| data.region(range.start));
        PivotSource::Cells { sheet, range }
    }

    /// Значение сводной по имени столбца источника.
    pub fn pivot_value(
        &self,
        pivot: &PivotTable,
        spec: &PivotValueSpec,
    ) -> Result<PivotValue, EditError> {
        let field = pivot.field(&spec.field);
        let field = field.ok_or(EditError::Rule(NO_FIELD))?;
        let is_number = |value: &Value| matches!(value, Value::Number(_) | Value::Blank);
        let total = spec.total.unwrap_or_else(|| {
            if pivot.fields[field].formula.is_some() {
                return PivotTotal::Sum;
            }
            if pivot.source == PivotSource::Model {
                return self.model_total(&pivot.fields[field].name);
            }
            // У открытой сводной копии данных ещё нет.
            let records = pivot.records.clone();
            let records = records.or_else(|| self.records(&pivot.source).ok().map(Arc::new));
            let column = records
                .as_ref()
                .and_then(|records| records.columns.get(field));
            let is_numeric = column.is_some_and(|column| column.iter().all(is_number));
            match is_numeric {
                true => PivotTotal::Sum,
                false => PivotTotal::Count,
            }
        });
        let name = spec.name.clone().unwrap_or_else(|| {
            let language = self.book.environment.language;
            let base = pivot.value_name(field, total, language);
            let is_free = |name: &String| pivot.values.iter().all(|value| value.name != *name);
            let mut names = std::iter::once(base.clone())
                .chain((2..).map(|number: u32| format!("{base}{number}")));
            names.find(is_free).unwrap_or_default()
        });
        Ok(PivotValue {
            field,
            total,
            show: spec.show,
            base: spec.base.clone(),
            name,
            number: spec.number.clone(),
        })
    }

    /// Строит сводную по диапазону или таблице.
    pub fn add_pivot(
        &self,
        source: PivotSource,
        place: PivotPlace,
        spec: &PivotSpec,
    ) -> Result<SheetsTransaction, EditError> {
        self.add_pivot_until(source, place, spec, &|| false)
    }

    /// То же с отменой: меры модели могут считаться долго.
    pub fn add_pivot_until(
        &self,
        source: PivotSource,
        place: PivotPlace,
        spec: &PivotSpec,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<SheetsTransaction, EditError> {
        let source = match source {
            PivotSource::Table(name) => match self.book.table(&name) {
                Some(table) => PivotSource::Table(table.name.clone()),
                None => PivotSource::Table(name),
            },
            source => source,
        };
        let data = self.pivot_data(&source, stop)?;
        let mut title = None;
        let (key, mut operations) = match place {
            PivotPlace::Cell(key) => (key, Vec::new()),
            PivotPlace::NewSheet => {
                let after = self.pivot_source(&source).map(|(sheet, _)| sheet);
                let name = self.free_name();
                let added = self.add_sheet(Some(&name), after)?;
                title = Some(name);
                let sheet = added.selection.map(|selection| selection.sheet);
                let sheet = sheet.ok_or(BookError::UnknownSheet)?;
                // Над сводной остаётся место для поля фильтра, как в Excel.
                (CellKey::new(sheet, Cell::new(2, 0)), added.operations)
            }
        };
        let ids = self.pivots().map(|(_, pivot)| pivot.id.0);
        let caches = self.pivots().map(|(_, pivot)| pivot.cache);
        let mut pivot = PivotTable {
            id: PivotId(self.lane.next(ids)),
            name: match &spec.name {
                Some(name) => name.trim().to_owned(),
                None => self.free_pivot_name(),
            },
            cache: self.lane.next(caches.chain([0])),
            source,
            fields: data.fields(),
            rows: Vec::new(),
            columns: Vec::new(),
            pages: Vec::new(),
            values: Vec::new(),
            values_on_rows: spec.values_on_rows,
            form: spec.form,
            indent: 0,
            fits_columns: true,
            is_classic: false,
            merges_labels: false,
            values_row: false,
            ignores_lists: false,
            row_totals: true,
            column_totals: true,
            style: Some(PivotTable::STYLE.to_owned()),
            captions: PivotCaptions::default(),
            range: Range::cell(key.cell),
            header_rows: 0,
            label_columns: 0,
            row_lines: Vec::new(),
            column_lines: Vec::new(),
            records: None,
            lock: None,
            origin: None,
            area: None,
            cube: None,
        };
        if pivot.source == PivotSource::Model {
            pivot.area = Some(self.free_table(&pivot.name));
        }
        let find = |names: &[String]| -> Result<Vec<usize>, EditError> {
            let fields = names.iter().map(|name| pivot.field(name));
            fields
                .collect::<Option<_>>()
                .ok_or(EditError::Rule(NO_FIELD))
        };
        let axes = PivotEdit::Axes {
            rows: find(&spec.rows)?,
            columns: find(&spec.columns)?,
            pages: find(&spec.pages)?,
        };
        pivot.change(&axes, self.book.environment.language)?;
        for value in &spec.values {
            let value = self.pivot_value(&pivot, value)?;
            pivot.values.push(value);
        }
        self.check_pivot_name(&pivot)?;
        let ready = self.arranged(pivot, &data)?;
        let selection = ready.selection(key.sheet);
        self.widen(key.sheet, &ready, &mut operations);
        let area = ready.pivot.area.clone().zip(title);
        let range = ready.pivot.range;
        self.replace_pivots(vec![(key.sheet, None, ready)], &mut operations)?;
        if let Some((area, title)) = area {
            // Нового листа в книге ещё нет, поэтому имя даём здесь.
            operations.push(mark(&area, &title, range));
        }
        Ok(SheetsTransaction::new(NEW, operations).select(selection))
    }

    /// Меняет сводную за один раз. Она и все сводные с общими данными читают источник
    /// заново.
    pub fn edit_pivot(
        &self,
        id: PivotId,
        edits: &[PivotEdit],
    ) -> Result<SheetsTransaction, EditError> {
        self.edit_pivot_until(id, edits, &|| false)
    }

    /// То же с отменой: меры модели могут считаться долго.
    pub fn edit_pivot_until(
        &self,
        id: PivotId,
        edits: &[PivotEdit],
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<SheetsTransaction, EditError> {
        let (sheet, own) = self.pivot(id).ok_or(EditError::Rule(NO_PIVOT))?;
        let selection = Selection::cell(CellKey::new(sheet, own.range.start));
        let output = self.edit_pivots(&[(id, edits.to_vec())], stop)?;
        Ok(output.select(selection))
    }

    /// Меняет несколько сводных с общими данными.
    pub(crate) fn edit_pivots(
        &self,
        changes: &[(PivotId, Vec<PivotEdit>)],
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<SheetsTransaction, EditError> {
        let mut changed: HashMap<PivotId, PivotTable> = HashMap::new();
        let mut sources: HashMap<u32, PivotSource> = HashMap::new();
        let mut grouped: HashMap<u32, PivotTable> = HashMap::new();
        for (id, edits) in changes {
            let (_, own) = self.pivot(*id).ok_or(EditError::Rule(NO_PIVOT))?;
            let mut new = own.clone();
            for edit in edits {
                new.change(edit, self.book.environment.language)?;
            }
            if new.name != own.name {
                self.check_pivot_name(&new)?;
            }
            // Новый источник относится ко всем сводным с этими данными.
            sources.insert(new.cache, new.source.clone());
            let is_group = |own: &PivotEdit| {
                matches!(
                    own,
                    PivotEdit::Group { .. }
                        | PivotEdit::Join { .. }
                        | PivotEdit::Release { .. }
                        | PivotEdit::Ranges { .. }
                        | PivotEdit::Formula { .. }
                )
            };
            if edits.iter().any(is_group) {
                grouped.insert(new.cache, new.clone());
            }
            changed.insert(*id, new);
        }
        let is_refresh = |(_, edits): &(PivotId, Vec<PivotEdit>)| {
            matches!(edits.as_slice(), [] | [PivotEdit::Refresh])
        };
        let label = match changes.iter().all(is_refresh) {
            true => REFRESH,
            false => CHANGE,
        };
        let mut all = Vec::new();
        for (home, pivot) in self.pivots() {
            let Some(source) = sources.get(&pivot.cache) else {
                continue;
            };
            let is_edited = changed.contains_key(&pivot.id);
            let mut new = changed.remove(&pivot.id).unwrap_or_else(|| PivotTable {
                source: source.clone(),
                ..pivot.clone()
            });
            if let Some(other) = grouped.get(&pivot.cache).filter(|_| !is_edited) {
                new.adopt(other);
            }
            all.push((home, pivot, new));
        }
        let mut operations = Vec::new();
        self.renew(all, stop, &mut operations)?;
        Ok(SheetsTransaction::new(label, operations))
    }

    /// Обновляет все сводные, которые приложение умеет обновлять. Возвращает
    /// и то, сколько сводных осталось прежними.
    pub fn refresh_pivots(&self) -> Result<(SheetsTransaction, usize), EditError> {
        let locked: HashSet<u32> = self
            .pivots()
            .filter(|(_, pivot)| pivot.lock.is_some())
            .map(|(_, pivot)| pivot.cache)
            .collect();
        let (mut all, mut skipped) = (Vec::new(), 0);
        for (sheet, pivot) in self.pivots() {
            // Данные модели читает её собственное обновление, а без источника
            // обновлять нечего.
            let is_apart = matches!(pivot.source, PivotSource::Model | PivotSource::Outside);
            match locked.contains(&pivot.cache) || is_apart {
                true => skipped += 1,
                false => all.push((sheet, pivot, pivot.clone())),
            }
        }
        let mut operations = Vec::new();
        self.renew(all, &|| false, &mut operations)?;
        Ok((SheetsTransaction::new(REFRESH, operations), skipped))
    }

    /// Обновляет сводные по модели. Их данные уже прочитаны.
    pub(crate) fn refresh_model_pivots(
        &self,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<(Vec<Operation>, usize), EditError> {
        let all: Vec<_> = self
            .pivots()
            .filter(|(_, pivot)| pivot.source == PivotSource::Model && pivot.lock.is_none())
            .map(|(sheet, pivot)| (sheet, pivot, pivot.clone()))
            .collect();
        let count = all.len();
        let mut operations = Vec::new();
        self.renew(all, stop, &mut operations)?;
        Ok((operations, count))
    }

    /// Убирает сводную вместе с её ячейками.
    pub fn remove_pivot(&self, id: PivotId) -> Result<SheetsTransaction, EditError> {
        let (sheet, own) = self.pivot(id).ok_or(EditError::Rule(NO_PIVOT))?;
        let layout = self.layout(sheet).ok_or(BookError::UnknownSheet)?;
        let mut pivots = layout.pivots.clone();
        pivots.retain(|pivot| pivot.id != id);
        let mut operations = Vec::new();
        self.leave_pivot_charts(id, &mut operations);
        self.leave_slicers(id, &mut operations);
        operations.push(Operation::SetPivots { sheet, pivots });
        if let Some(name) = self.pivot_mark(own) {
            operations.push(Operation::SetName {
                name,
                scope: None,
                formula: None,
            });
        }
        let merged = apart(&layout.merged, [own]);
        if merged != layout.merged {
            operations.push(Operation::SetMerged { sheet, merged });
        }
        for area in own.areas() {
            let keys = self.occupied(sheet, area).into_iter();
            operations.extend(keys.map(|key| Operation::SetCell {
                key,
                content: Content::Value(Value::Blank),
            }));
        }
        Ok(SheetsTransaction::new(REMOVE, operations)
            .select(Selection::cell(CellKey::new(sheet, own.range.start))))
    }

    /// Имя книги на месте сводной, если его не удалили.
    fn pivot_mark(&self, own: &PivotTable) -> Option<String> {
        let area = own.area.as_ref()?;
        let mut names = self.book.names().iter();
        let known = names.find(|known| known.scope.is_none() && known.name == *area);
        known.map(|known| known.name.clone())
    }

    fn free_pivot_name(&self) -> String {
        let base = self.book.environment.language;
        let base = base.pick("Сводная таблица", "PivotTable");
        let mut names = (1..).map(|number: u32| format!("{base}{number}"));
        let free = names.find(|name| self.pivots().all(|(_, pivot)| pivot.name != *name));
        free.unwrap_or_default()
    }

    /// Имена не повторяются во всей книге: по имени сводную находит агент.
    fn check_pivot_name(&self, own: &PivotTable) -> Result<(), EditError> {
        let name = own.name.to_lowercase();
        let mut others = self.pivots().filter(|(_, pivot)| pivot.id != own.id);
        let is_taken = others.any(|(_, pivot)| pivot.name.to_lowercase() == name);
        match is_taken || name.trim().is_empty() || name.chars().count() > 255 {
            true => Err(EditError::Rule(NAME_TAKEN)),
            false => Ok(()),
        }
    }

    fn arranged(&self, mut pivot: PivotTable, data: &PivotData<'_>) -> Result<Ready, EditError> {
        for value in &mut pivot.values {
            let is_share = value.show.is_percentage();
            // Обычный вид значения отдельным форматом не считается.
            value.number = value
                .number
                .take()
                .filter(|number| !number.is_general() && !(is_share && number.code() == "0.00%"));
        }
        pivot.check_names()?;
        let placed = pivot.arrange(data, self.pivot_words())?;
        // Пустые ячейки книгу не увеличивают, их в широкой сводной большинство.
        let filled = placed.iter().filter(|own| !own.value.is_blank()).count();
        if filled as u64 > MAX_CELLS {
            return Err(EditError::TooManyCells(pivot.range));
        }
        pivot.records = match data {
            PivotData::Cells(records) => Some(Arc::clone(records)),
            PivotData::Model(_) => None,
        };
        Ok(Ready { pivot, placed })
    }

    fn renew(
        &self,
        all: Vec<(SheetId, &PivotTable, PivotTable)>,
        stop: &(dyn Fn() -> bool + Sync),
        operations: &mut Vec<Operation>,
    ) -> Result<(), EditError> {
        for (_, old, _) in &all {
            if let Some(reason) = old.lock {
                let reason = if all.len() > 1 { SHARED } else { reason };
                return Err(EditError::Locked(reason));
            }
        }
        let mut known: HashMap<u32, PivotData<'_>> = HashMap::new();
        let mut output = Vec::new();
        for (sheet, old, new) in all {
            let data = match known.get(&new.cache) {
                Some(data) => data.clone(),
                None => {
                    // Источника в книге нет, остаётся копия из файла.
                    let copy = new.records.clone();
                    let data = match copy.filter(|_| new.source == PivotSource::Outside) {
                        Some(records) => PivotData::Cells(records),
                        None => self.pivot_data(&new.source, stop)?,
                    };
                    known.insert(new.cache, data.clone());
                    data
                }
            };
            output.push((sheet, Some(old), self.arranged(new, &data)?));
        }
        self.replace_pivots(output, operations)
    }

    fn replace_pivots(
        &self,
        all: Vec<(SheetId, Option<&PivotTable>, Ready)>,
        operations: &mut Vec<Operation>,
    ) -> Result<(), EditError> {
        self.check_room(&all)?;
        let mut sheets: Vec<SheetId> = all.iter().map(|(sheet, ..)| *sheet).collect();
        sheets.dedup();
        for sheet in sheets.iter().collect::<HashSet<_>>() {
            let known = self.layout(*sheet).map(|layout| layout.pivots.clone());
            let mut pivots = known.unwrap_or_default();
            for (_, _, ready) in all.iter().filter(|(home, ..)| home == sheet) {
                match pivots.iter_mut().find(|own| own.id == ready.pivot.id) {
                    Some(own) => *own = ready.pivot.clone(),
                    None => pivots.push(ready.pivot.clone()),
                }
            }
            operations.push(Operation::SetPivots {
                sheet: *sheet,
                pivots,
            });
            let here = || all.iter().filter(|(home, ..)| home == sheet);
            let old = here().filter_map(|(_, old, _)| *old);
            let known = self.layout(*sheet).map(|layout| layout.merged.as_slice());
            let known = known.unwrap_or_default();
            let mut merged = apart(known, old);
            merged.extend(here().flat_map(|(.., ready)| ready.pivot.merges()));
            if merged != known {
                operations.push(Operation::SetMerged {
                    sheet: *sheet,
                    merged,
                });
            }
        }
        for (sheet, old, ready) in &all {
            if old.is_some() && ready.pivot.fits_columns {
                self.widen(*sheet, ready, operations);
            }
            self.write_cells(*sheet, *old, ready, operations);
            let own = &ready.pivot;
            let is_moved = old.is_none_or(|old| old.range != own.range);
            if let (Some(area), Some(data), true) = (&own.area, self.book.sheet(*sheet), is_moved) {
                operations.push(mark(area, &data.name, own.range));
            }
        }
        let changed = all.iter().map(|(sheet, _, ready)| (*sheet, &ready.pivot));
        self.follow_pivot_charts(changed, operations)?;
        Ok(())
    }

    /// Не закроет ли новая область чужое содержимое.
    fn check_room(&self, all: &[(SheetId, Option<&PivotTable>, Ready)]) -> Result<(), EditError> {
        for (index, (sheet, _, ready)) in all.iter().enumerate() {
            let Some(layout) = self.layout(*sheet) else {
                // Новый лист пуст.
                continue;
            };
            let is_over = |known: &Range| {
                let mut areas = ready.pivot.areas();
                areas.any(|area| area.intersection(known).is_some())
            };
            let old = all.iter().filter(|(home, ..)| home == sheet);
            let merged = apart(&layout.merged, old.filter_map(|(_, old, _)| *old));
            let moving: Vec<PivotId> = all.iter().map(|(.., ready)| ready.pivot.id).collect();
            let still = layout
                .pivots
                .iter()
                .filter(|own| !moving.contains(&own.id))
                .flat_map(PivotTable::areas);
            let others = all[..index]
                .iter()
                .filter(|(home, ..)| home == sheet)
                .flat_map(|(.., other)| other.pivot.areas());
            let tables = self.book.tables().iter();
            let tables = tables.filter(|table| table.sheet == *sheet);
            let filter = layout.filter.iter().map(|filter| filter.range);
            let mut busy = still
                .chain(others)
                .chain(tables.map(|table| table.range))
                .chain(merged)
                .chain(filter);
            if busy.any(|known| is_over(&known)) {
                return Err(EditError::Rule(OCCUPIED));
            }
            let leaving: Vec<Range> = all
                .iter()
                .filter(|(home, ..)| home == sheet)
                .filter_map(|(_, old, _)| *old)
                .flat_map(PivotTable::areas)
                .collect();
            let is_free = |key: &CellKey| leaving.iter().any(|area| area.contains(key.cell));
            for area in ready.pivot.areas() {
                if !self.occupied(*sheet, area).iter().all(is_free) {
                    return Err(EditError::Rule(OCCUPIED));
                }
            }
        }
        Ok(())
    }

    fn write_cells(
        &self,
        sheet: SheetId,
        old: Option<&PivotTable>,
        ready: &Ready,
        operations: &mut Vec<Operation>,
    ) {
        // Форматы, которые ставила сама сводная, вместе с ней и уходят.
        let own = old.iter().flat_map(|old| &old.values);
        let own = own.filter_map(|value| value.number.as_ref());
        let mut stale: Vec<&str> = own.map(NumberFormat::code).collect();
        stale.extend([NumberFormat::DATE, NumberFormat::DATE_TIME, "0.00%"]);
        let mut filled: HashMap<Cell, &Placed> = HashMap::new();
        for placed in &ready.placed {
            filled.insert(placed.cell, placed);
        }
        let mut left = Vec::new();
        for area in old.iter().flat_map(|old| old.areas()) {
            let keys = self.occupied(sheet, area).into_iter();
            left.extend(keys.map(|key| key.cell));
        }
        left.retain(|cell| !filled.contains_key(cell));
        left.sort_unstable();
        left.dedup();
        type Align = Option<(HorizontalAlign, VerticalAlign)>;
        let mut formats: Vec<((StyleId, NumberFormat, u8, Align), StyleId)> = Vec::new();
        let centers = ready.pivot.merged_cells();
        let old_centers = old.map(PivotTable::merged_cells).unwrap_or_default();
        let blank = Placed {
            cell: Cell::default(),
            value: Value::Blank,
            number: None,
            indent: None,
        };
        let vacated = left.iter().map(|cell| (*cell, &blank));
        let placed = ready.placed.iter().map(|placed| (placed.cell, placed));
        for (cell, placed) in vacated.chain(placed) {
            let key = CellKey::new(sheet, cell);
            if self.book.value(key) != placed.value || self.book.formula(key).is_some() {
                operations.push(Operation::SetCell {
                    key,
                    content: Content::Value(placed.value.clone()),
                });
            }
            let known = self.format(key);
            let number = match &placed.number {
                Some(number) if *number != known.number => number.clone(),
                None if old.is_some() && stale.contains(&known.number.code()) => {
                    NumberFormat::default()
                }
                _ => known.number.clone(),
            };
            // Отступ прежней подписи на её месте не остаётся.
            let was_label = old.is_some_and(|old| {
                let edge = old.range.start.column + old.label_columns;
                old.range.contains(cell) && cell.column < edge
            });
            let indent = match placed.indent {
                Some(indent) => indent,
                None if was_label => 0,
                None => known.indent,
            };
            // Excel ставит объединённую подпись посередине.
            let align = match (centers.contains(&cell), old_centers.contains(&cell)) {
                (true, _) => Some((HorizontalAlign::Center, VerticalAlign::Center)),
                (false, true) => Some((HorizontalAlign::General, VerticalAlign::Bottom)),
                _ => None,
            };
            let align = align.filter(|own| *own != (known.horizontal, known.vertical));
            if number == known.number && indent == known.indent && align.is_none() {
                continue;
            }
            let pattern = (self.style(key), number, indent, align);
            let ready = formats.iter().find(|(known, _)| *known == pattern);
            let style = match ready {
                Some((_, style)) => *style,
                None => {
                    let mut format = known.clone();
                    format.number = pattern.1.clone();
                    if indent != known.indent {
                        format.set_indent(indent);
                        // Выравнивание влево ставил сам отступ.
                        if indent == 0 && format.horizontal == HorizontalAlign::Left {
                            format.horizontal = HorizontalAlign::General;
                        }
                    }
                    if let Some((horizontal, vertical)) = align {
                        (format.horizontal, format.vertical) = (horizontal, vertical);
                    }
                    let style = self.intern(format, key, operations);
                    formats.push((pattern, style));
                    style
                }
            };
            operations.push(Operation::SetStyle {
                key,
                style: Some(style),
            });
        }
    }

    /// Расширяет столбцы сводной под подписи и числа. Сужать их незачем: рядом
    /// могут стоять другие данные.
    fn widen(&self, sheet: SheetId, ready: &Ready, operations: &mut Vec<Operation>) {
        let language = self.book.environment.language;
        let mut widths: std::collections::BTreeMap<u32, f64> = Default::default();
        for placed in &ready.placed {
            let count = match &placed.value {
                Value::Text(text) => text.chars().count(),
                Value::Number(_) => {
                    let known = self.format(CellKey::new(sheet, placed.cell)).number.clone();
                    let number = placed.number.as_ref().unwrap_or(&known);
                    let is_1904 = self.book.settings.date_1904;
                    let shown = number.render(&placed.value, language, is_1904);
                    shown.text.chars().count()
                }
                _ => continue,
            };
            let indent = f64::from(placed.indent.unwrap_or(0)) * 9.0;
            let wanted = (count as f64 * 6.2 + 12.0 + indent).min(220.0);
            let width = widths.entry(placed.cell.column).or_default();
            *width = width.max(wanted);
        }
        let layout = self.layout(sheet);
        for (column, width) in widths {
            if width > layout.map_or(48.0, |layout| layout.width(column)) {
                operations.push(Operation::SetWidth {
                    sheet,
                    column,
                    width: Some(width),
                });
            }
        }
    }
}

/// Объединения листа, которые стоят вне этих сводных.
fn apart<'a>(merged: &[Range], pivots: impl IntoIterator<Item = &'a PivotTable>) -> Vec<Range> {
    let owners: Vec<Range> = pivots
        .into_iter()
        .filter(|own| own.merges_labels)
        .map(|own| own.range)
        .collect();
    let is_own = |range: &Range| {
        let mut owners = owners.iter();
        owners.any(|own| own.intersection(range).is_some())
    };
    merged.iter().copied().filter(|own| !is_own(own)).collect()
}

/// Посчитанная сводная и её ячейки.
struct Ready {
    pivot: PivotTable,
    placed: Vec<Placed>,
}

impl Ready {
    fn selection(&self, sheet: SheetId) -> Selection {
        Selection::cell(CellKey::new(sheet, self.pivot.range.start))
    }
}
