//! Модель данных книги: таблицы, связи, вычисляемые столбцы, меры и отчёты.

use std::sync::Arc;

use ro_calc::{CellKey, Range, SheetId, Value};
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_mashup::{EXCEL_EPOCH, TICKS_PER_DAY, Value as QueryValue};
use ro_model::{
    CalculatedColumn, Dataset, Kind, Kpi, Limits, Measure, Model, ModelTable, PlacedReport,
    Relation, Report, Scalar, SortedColumn, SourceColumn, SourceTable, TableSource,
};

use super::cube::{CubeLink, ModelCube};
use super::host::{named_range, plain};
use super::load::Loaded;
use super::{QueryAccess, QueryGrid, explained, model_error};
use ro_session::Model as _;

use crate::{EditError, Operation, SheetsTransaction, Workbook};

/// Что обновилось вместе с моделью.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModelRefresh {
    pub reports: usize,
    pub pivots: usize,
    /// Ячейки с функциями CUBE и сколько из них дали ошибку.
    pub formulas: usize,
    pub errors: usize,
}

impl Localize for ModelRefresh {
    fn localize(&self, language: Language) -> String {
        let Self {
            reports,
            pivots,
            formulas,
            errors,
        } = self;
        let mut text = tr!(
            language,
            "Отчётов обновлено: {reports}, сводных: {pivots}, формул CUBE: {formulas}",
            "Reports refreshed: {reports}, pivot tables: {pivots}, CUBE formulas: {formulas}"
        );
        if *errors > 0 {
            text.push_str(&tr!(
                language,
                ", из них с ошибкой: {errors}",
                ", with an error: {errors}"
            ));
        }
        text
    }
}

const MODEL: Phrase = Phrase::new("Модель данных", "Data model");

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn missing(kind: (&str, &str), name: &str) -> EditError {
    explained(
        format!("{} {name}: в модели нет", kind.0),
        format!("{} {name} is not in the model", kind.1),
    )
}

fn check_name(name: &str) -> Result<(), EditError> {
    if name.trim().is_empty() || name.chars().count() > 255 {
        return Err(explained("укажите имя", "enter a name"));
    }
    Ok(())
}

fn check_formula(place: &str, formula: &str) -> Result<(), EditError> {
    ro_model::syntax::expression(formula)
        .map(|_| ())
        .map_err(|fault| {
            let EditError::Analysis { russian, english } = model_error(&fault) else {
                return model_error(&fault);
            };
            explained(format!("{place}: {russian}"), format!("{place}: {english}"))
        })
}

impl Workbook {
    pub fn data_model(&self) -> &Model {
        &self.sources.definition
    }

    fn change_model(
        &self,
        change: impl FnOnce(&mut Model) -> Result<(), EditError>,
    ) -> Result<SheetsTransaction, EditError> {
        let mut model = self.sources.definition.clone();
        change(&mut model)?;
        Ok(self.change_sources(MODEL, |sources| sources.definition = model))
    }

    fn stored(&self) -> Result<&Arc<dyn crate::StoredTables>, EditError> {
        self.sources
            .stored
            .as_ref()
            .map(|own| &own.0)
            .ok_or_else(|| {
                explained(
                    "в книге нет данных Power Pivot",
                    "the workbook has no Power Pivot data",
                )
            })
    }

    /// Есть ли в книге модель Power Pivot, которую ещё не взяли в модель
    /// RustOffice.
    pub fn has_unused_power_pivot(&self) -> bool {
        let tables = &self.sources.definition.tables;
        let is_stored = |own: &ModelTable| matches!(own.source, TableSource::Stored(_));
        self.sources.stored.is_some() && !tables.iter().any(is_stored)
    }

    /// Переносит таблицы, связи, меры и показатели Power Pivot в модель
    /// RustOffice. Данные остаются в модели Excel и читаются оттуда, сама она
    /// не меняется.
    pub fn use_power_pivot(&self) -> Result<SheetsTransaction, EditError> {
        let stored = self.stored()?.model();
        let stored = stored.map_err(|fault| model_error(&fault))?;
        self.change_model(|model| {
            for own in &stored.tables {
                if model.table(&own.name).is_some() {
                    return Err(explained(
                        format!("таблица {} уже есть в модели", own.name),
                        format!("the table {} is already in the model", own.name),
                    ));
                }
            }
            for own in &stored.measures {
                if model.measure(&own.name).is_some() {
                    return Err(explained(
                        format!("мера {} уже есть в модели", own.name),
                        format!("the measure {} is already in the model", own.name),
                    ));
                }
            }
            model.tables.extend(stored.tables);
            model.relations.extend(stored.relations);
            model.measures.extend(stored.measures);
            model.kpis.extend(stored.kpis);
            Ok(())
        })
    }

    /// Добавляет таблицу в модель или меняет её источник. Вычисляемые столбцы
    /// прежней таблицы остаются.
    pub fn set_model_table(
        &self,
        name: &str,
        source: TableSource,
        date_column: Option<String>,
    ) -> Result<SheetsTransaction, EditError> {
        check_name(name)?;
        match &source {
            TableSource::Sheet(own) => {
                self.source_range(own)?;
            }
            TableSource::Query(own) => {
                self.known_query(own)?;
            }
            TableSource::Formula(formula) => check_formula(name, formula)?,
            TableSource::Stored(_) => {
                self.stored()?;
            }
        }
        self.change_model(|model| {
            let known = model.tables.iter_mut().find(|own| same(&own.name, name));
            match known {
                Some(table) => {
                    table.source = source;
                    table.date_column = date_column;
                }
                None => model.tables.push(ModelTable {
                    name: name.trim().to_owned(),
                    source,
                    columns: Vec::new(),
                    date_column,
                    sorted: Vec::new(),
                }),
            }
            Ok(())
        })
    }

    /// Убирает таблицу вместе с её связями и мерами.
    pub fn remove_model_table(&self, name: &str) -> Result<SheetsTransaction, EditError> {
        self.change_model(|model| {
            if model.table(name).is_none() {
                return Err(missing(("таблицы", "the table"), name));
            }
            model.tables.retain(|own| !same(&own.name, name));
            model
                .relations
                .retain(|own| !same(&own.from.0, name) && !same(&own.to.0, name));
            model.measures.retain(|own| !same(&own.table, name));
            let measures = &model.measures;
            let has = |name: &str| measures.iter().any(|own| same(&own.name, name));
            model.kpis.retain(|own| has(&own.measure));
            Ok(())
        })
    }

    /// Вычисляемый столбец. `None` вместо формулы удаляет его.
    pub fn set_model_column(
        &self,
        table: &str,
        name: &str,
        formula: Option<&str>,
    ) -> Result<SheetsTransaction, EditError> {
        check_name(name)?;
        if let Some(formula) = formula {
            check_formula(&format!("{table}[{name}]"), formula)?;
        }
        self.change_model(|model| {
            let own = model.tables.iter_mut().find(|own| same(&own.name, table));
            let own = own.ok_or_else(|| missing(("таблицы", "the table"), table))?;
            let place = own.columns.iter().position(|own| same(&own.name, name));
            match (place, formula) {
                (Some(at), Some(formula)) => formula.clone_into(&mut own.columns[at].formula),
                (None, Some(formula)) => own.columns.push(CalculatedColumn {
                    name: name.trim().to_owned(),
                    formula: formula.to_owned(),
                }),
                (Some(at), None) => {
                    own.columns.remove(at);
                    own.sorted
                        .retain(|own| !same(&own.column, name) && !same(&own.by, name));
                }
                (None, None) => return Err(missing(("столбца", "the column"), name)),
            }
            Ok(())
        })
    }

    /// Порядок значений столбца по другому столбцу той же таблицы. `None`
    /// возвращает обычный порядок. Есть ли столбцы, видно при чтении данных.
    pub fn sort_model_column(
        &self,
        table: &str,
        name: &str,
        by: Option<&str>,
    ) -> Result<SheetsTransaction, EditError> {
        check_name(name)?;
        if by.is_some_and(|by| by.trim().is_empty() || same(by, name)) {
            return Err(explained(
                "укажите другой столбец, по которому идёт порядок",
                "enter another column to sort by",
            ));
        }
        self.change_model(|model| {
            let own = model.tables.iter_mut().find(|own| same(&own.name, table));
            let own = own.ok_or_else(|| missing(("таблицы", "the table"), table))?;
            let before = own.sorted.len();
            own.sorted.retain(|own| !same(&own.column, name));
            match by {
                Some(by) => own.sorted.push(SortedColumn {
                    column: name.trim().to_owned(),
                    by: by.trim().to_owned(),
                }),
                None if own.sorted.len() == before => {
                    return Err(missing(
                        ("порядка столбца", "the order of the column"),
                        name,
                    ));
                }
                None => {}
            }
            Ok(())
        })
    }

    /// Мера. `None` вместо меры удаляет её.
    pub fn set_measure(
        &self,
        name: &str,
        measure: Option<Measure>,
    ) -> Result<SheetsTransaction, EditError> {
        check_name(name)?;
        if let Some(measure) = &measure {
            check_formula(&format!("[{name}]"), &measure.formula)?;
        }
        self.change_model(|model| {
            let place = model.measures.iter().position(|own| same(&own.name, name));
            match (place, measure) {
                (Some(at), Some(measure)) => model.measures[at] = measure,
                (None, Some(measure)) => model.measures.push(measure),
                (Some(at), None) => {
                    model.kpis.retain(|own| !same(&own.measure, name));
                    model.measures.remove(at);
                }
                (None, None) => return Err(missing(("меры", "the measure"), name)),
            }
            Ok(())
        })
    }

    /// Показатель KPI у меры. `None` удаляет его.
    pub fn set_kpi(&self, measure: &str, kpi: Option<Kpi>) -> Result<SheetsTransaction, EditError> {
        self.change_model(|model| {
            let own = model
                .measure(measure)
                .ok_or_else(|| missing(("меры", "the measure"), measure))?;
            let name = own.name.clone();
            let Some(mut kpi) = kpi else {
                if model.kpi(&name).is_none() {
                    return Err(missing(("показателя", "the KPI"), measure));
                }
                model.kpis.retain(|own| !same(&own.measure, &name));
                return Ok(());
            };
            kpi.measure = name;
            check_formula(&format!("[{}]", kpi.goal_name()), &kpi.goal)?;
            if kpi.low > kpi.high {
                return Err(explained(
                    "первый порог больше второго",
                    "the first threshold is above the second",
                ));
            }
            for name in [kpi.goal_name(), kpi.status_name()] {
                if model.measure(&name).is_some() {
                    return Err(explained(
                        format!("мера {name} уже есть, переименуйте её"),
                        format!("the measure {name} already exists, rename it"),
                    ));
                }
            }
            model.kpis.retain(|own| !same(&own.measure, &kpi.measure));
            model.kpis.push(kpi);
            Ok(())
        })
    }

    /// Создаёт связь или меняет её признаки. Столбцы проверяются сразу, а
    /// повторы ключей — при расчёте.
    pub fn set_relation(&self, relation: Relation) -> Result<SheetsTransaction, EditError> {
        self.change_model(|model| {
            for (table, _) in [&relation.from, &relation.to] {
                if model.table(table).is_none() {
                    return Err(missing(("таблицы", "the table"), table));
                }
            }
            let ends = |own: &Relation| (own.from.clone(), own.to.clone());
            match model
                .relations
                .iter()
                .position(|own| ends(own) == ends(&relation))
            {
                Some(at) => model.relations[at] = relation,
                None => model.relations.push(relation),
            }
            Ok(())
        })
    }

    pub fn remove_relation(
        &self,
        from: &(String, String),
        to: &(String, String),
    ) -> Result<SheetsTransaction, EditError> {
        self.change_model(|model| {
            let before = model.relations.len();
            model
                .relations
                .retain(|own| !(own.from == *from && own.to == *to));
            if model.relations.len() == before {
                return Err(missing(("связи", "the relationship"), &from.0));
            }
            Ok(())
        })
    }

    /// Читает источники и готовит модель к расчёту.
    pub fn load_model(
        &self,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Dataset, EditError> {
        let model = &self.sources.definition;
        if model.tables.is_empty() {
            return Err(explained(
                "в модели данных нет таблиц",
                "the data model has no tables",
            ));
        }
        let mut sources = Vec::with_capacity(model.tables.len());
        for table in &model.tables {
            let columns = match &table.source {
                TableSource::Sheet(name) => self.sheet_columns(name)?,
                TableSource::Query(name) => {
                    let value = self.evaluated(name, None, access, stop)?;
                    query_columns(&value.into_table())
                }
                TableSource::Formula(_) => continue,
                TableSource::Stored(name) => {
                    let read = self.stored()?.read(name);
                    read.map_err(|fault| model_error(&fault))?
                }
            };
            sources.push(SourceTable {
                name: table.name.clone(),
                columns,
            });
        }
        Dataset::load(
            model,
            sources,
            self.book.environment.now,
            self.book.environment.language,
            Limits::default(),
            stop,
        )
        .map_err(|fault| model_error(&fault))
    }

    /// Выполняет запрос DAX. Книга не меняется.
    pub fn run_dax(
        &self,
        text: &str,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<QueryGrid, EditError> {
        let data = self.load_model(access, stop)?;
        let answer = data
            .query(text, stop)
            .map_err(|fault| model_error(&fault))?;
        Ok(QueryGrid::from_answer(answer, self.book.settings.date_1904))
    }

    /// Строит отчёт по модели на новом листе. План сохраняется в книге, поэтому
    /// отчёт можно обновить.
    pub fn add_report(
        &self,
        name: &str,
        report: &Report,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Loaded, EditError> {
        let grid = self.run_report(report, access, stop)?;
        let (mut loaded, area) = self.load_report(&grid, name, stop)?;
        let edit = self.change_model(|model| {
            model.reports.retain(|own| !same(&own.area, &area));
            model.reports.push(PlacedReport {
                area,
                plan: report.clone(),
            });
            Ok(())
        })?;
        loaded.edit.operations.extend(edit.operations);
        Ok(loaded)
    }

    /// Где на листе лежит отчёт. `None`, если лист или имя удалены.
    pub fn report_area(&self, area: &str) -> Option<(SheetId, Range)> {
        let own = self.book.names().iter().find(|own| same(&own.name, area))?;
        named_range(self, &own.source, own.scope)
    }

    /// Читает источники модели заново одной правкой: пересчитывает отчёты на их
    /// местах и формулы с функциями CUBE. Отчёты с удалённым листом
    /// пропускаются.
    pub fn refresh_model(
        &self,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<(SheetsTransaction, ModelRefresh), EditError> {
        let data = self.load_model(access, stop)?;
        let mut draft = self.clone();
        let mut operations = Vec::new();
        let mut done = ModelRefresh::default();
        for own in &self.sources.definition.reports {
            if self.report_area(&own.area).is_none() {
                continue;
            }
            let grid = data
                .report(&own.plan, stop)
                .map_err(|fault| model_error(&fault))?;
            let edit = draft.refill_report(&own.area, &grid, stop)?;
            for operation in &edit {
                draft.apply(operation)?;
            }
            operations.extend(edit);
            done.reports += 1;
        }
        let cube = ModelCube::new(data, self.book.settings.date_1904);
        let cells = self.book.cube_cells();
        done.formulas = cells.len();
        let link = Operation::SetCube(CubeLink::new(Some(Arc::new(cube))));
        draft.apply(&link)?;
        operations.push(link);
        let (pivots, count) = draft.refresh_model_pivots(stop)?;
        for operation in &pivots {
            draft.apply(operation)?;
        }
        operations.extend(pivots);
        done.pivots = count;
        let mut edit = Vec::new();
        if !cells.is_empty() {
            edit.push(Operation::Calculate {
                all: false,
                now: None,
            });
        }
        // Здесь считаются все ответы. Сама правка возьмёт их уже готовыми.
        for operation in &edit {
            draft.apply(operation)?;
        }
        let errors = cells
            .iter()
            .filter(|key| draft.book.view(**key).value.is_error());
        done.errors = errors.count();
        operations.extend(edit);
        let label = Phrase::new("Обновление модели", "Refresh the model");
        Ok((SheetsTransaction::new(label, operations), done))
    }

    pub fn run_report(
        &self,
        report: &Report,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<ro_model::Grid, EditError> {
        let data = self.load_model(access, stop)?;
        data.report(report, stop)
            .map_err(|fault| model_error(&fault))
    }

    /// Область таблицы или имени: лист, заголовок, данные.
    fn source_range(&self, name: &str) -> Result<(SheetId, Option<Range>, Range), EditError> {
        if let Some(own) = self.table(name) {
            return Ok((own.table.sheet, None, own.table.data()));
        }
        let known = self.book.names().iter().find(|own| same(&own.name, name));
        let found = known.and_then(|own| named_range(self, &own.source, own.scope));
        let (sheet, range) = found.ok_or_else(|| {
            explained(
                format!("таблица или имя {name} не найдены"),
                format!("the table or name {name} was not found"),
            )
        })?;
        if range.rows() < 2 {
            return Err(explained(
                format!("в диапазоне {name} нет строк данных"),
                format!("the range {name} has no data rows"),
            ));
        }
        let header = Range::new(
            range.start,
            ro_calc::Cell::new(range.start.row, range.end.column),
        );
        let data = Range::new(
            ro_calc::Cell::new(range.start.row + 1, range.start.column),
            range.end,
        );
        Ok((sheet, Some(header), data))
    }

    fn sheet_columns(&self, name: &str) -> Result<Vec<SourceColumn>, EditError> {
        let (sheet, header, data) = self.source_range(name)?;
        let titles: Vec<String> = match (header, self.table(name)) {
            (Some(header), _) => header
                .cells()
                .map(|cell| match plain(self, CellKey::new(sheet, cell)) {
                    Value::Text(text) => text.to_string(),
                    Value::Number(number) => ro_calc::general_text(number),
                    _ => ro_calc::column_name(cell.column),
                })
                .collect(),
            (None, Some(own)) => own.table.columns.into_iter().map(|own| own.name).collect(),
            (None, None) => Vec::new(),
        };
        let shift = f64::from(u8::from(self.book.settings.date_1904)) * 1_462.0;
        Ok(titles
            .into_iter()
            .zip(data.start.column..)
            .map(|(name, column)| {
                let values = (data.start.row..=data.end.row)
                    .map(|row| {
                        let key = CellKey::new(sheet, ro_calc::Cell::new(row, column));
                        match plain(self, key) {
                            Value::Number(number) if self.format(key).number.is_date() => {
                                Scalar::Date(number + shift)
                            }
                            Value::Number(number) => Scalar::Number(number),
                            Value::Text(text) => Scalar::Text(text),
                            Value::Bool(value) => Scalar::Logical(value),
                            // Ошибка на листе в модели — пустое значение.
                            _ => Scalar::Blank,
                        }
                    })
                    .collect();
                SourceColumn {
                    name,
                    kind: Kind::Any,
                    values,
                }
            })
            .collect())
    }
}

fn query_columns(table: &ro_mashup::Table) -> Vec<SourceColumn> {
    let day = TICKS_PER_DAY as f64;
    let moment =
        |ticks: i64| Scalar::Date((ticks - i64::from(EXCEL_EPOCH) * TICKS_PER_DAY) as f64 / day);
    table
        .names
        .list()
        .iter()
        .enumerate()
        .map(|(at, name)| SourceColumn {
            name: name.to_string(),
            kind: Kind::Any,
            values: table
                .column(at)
                .map(|cell| match cell {
                    Ok(QueryValue::Number(number)) => Scalar::Number(*number),
                    Ok(QueryValue::Text(text)) => Scalar::Text(text.clone()),
                    Ok(QueryValue::Logical(value)) => Scalar::Logical(*value),
                    Ok(QueryValue::Date(days)) => Scalar::Date(f64::from(days - EXCEL_EPOCH)),
                    Ok(QueryValue::DateTime(ticks) | QueryValue::DateTimeZone(ticks, _)) => {
                        moment(*ticks)
                    }
                    Ok(QueryValue::Time(ticks)) => Scalar::Date(*ticks as f64 / day),
                    Ok(QueryValue::Duration(ticks)) => Scalar::Number(*ticks as f64 / day),
                    _ => Scalar::Blank,
                })
                .collect(),
        })
        .collect()
}
