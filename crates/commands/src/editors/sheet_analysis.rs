//! Запросы Power Query и модель данных для CLI и MCP.

use std::sync::Arc;

use ro_documents::{OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize, tr};
use ro_mashup::{Fault, FileEntry, PageNode, PageTable, PdfRequest, PdfTable};
use ro_model::{
    Kpi, Measure, Relation, Report, ReportField, ReportFilter, ReportValue, TableSource,
};
use ro_sheets::{Loaded, QueryAccess, QueryGrid, SheetsTransaction, Workbook};
use serde_json::{Value as Json, json};

use super::message;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, Item, ReportPlan};

/// Сколько строк ответа показать в описании правки.
const SHOWN_ROWS: usize = 20;
/// Длиннее значение в описании обрезается.
const SHOWN_TEXT: usize = 60;

/// Файл, который запросу разрешили прочитать.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryInput {
    pub path: String,
    pub bytes: Arc<[u8]>,
}

/// Запрос видит только приложенные файлы. Сети у CLI и MCP нет.
struct Inputs<'a> {
    files: &'a [QueryInput],
    language: Language,
}

fn plain(path: &str) -> String {
    path.replace('\\', "/")
}

impl QueryAccess for Inputs<'_> {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, Fault> {
        let wanted = plain(path);
        let found = self.files.iter().find(|own| plain(&own.path) == wanted);
        found.map(|own| own.bytes.to_vec()).ok_or_else(|| {
            Fault::source(
                format!("добавьте файл в files: {path}"),
                format!("add the file to files: {path}"),
            )
        })
    }

    fn read_folder(&self, path: &str, is_deep: bool) -> Result<Vec<FileEntry>, Fault> {
        let folder = format!("{}/", plain(path).trim_end_matches('/'));
        Ok(self
            .files
            .iter()
            .filter_map(|own| {
                let full = plain(&own.path);
                let rest = full.strip_prefix(&folder)?;
                let (inner, name) = rest.rsplit_once('/').map_or(("", rest), |own| own);
                if !inner.is_empty() && !is_deep {
                    return None;
                }
                let end = full.len() - name.len();
                Some(FileEntry {
                    name: name.to_owned(),
                    folder: full[..end].to_owned(),
                    content: Some(own.bytes.to_vec()),
                    created: None,
                    modified: None,
                })
            })
            .collect())
    }

    fn read_page(&self, data: &[u8]) -> Result<Vec<PageTable>, Fault> {
        Ok(page_tables(data))
    }

    fn select_page(
        &self,
        data: &[u8],
        row: Option<&str>,
        columns: &[&str],
    ) -> Result<Vec<Vec<Option<PageNode>>>, Fault> {
        select_page(data, row, columns)
    }

    fn read_pdf(&self, data: &[u8], request: &PdfRequest) -> Result<Vec<PdfTable>, Fault> {
        pdf_tables(data, request)
    }

    fn open(&self, data: &[u8]) -> Result<Workbook, Fault> {
        let opened = OpenDocument::open(data.to_vec(), &OpenOptions::default());
        match opened {
            Ok(OpenDocument::Sheets(opened)) => Ok(opened.session.model().clone()),
            Ok(_) => Err(Fault::format("это не книга", "this is not a workbook")),
            Err(error) => Err(Fault::format(
                error.localize(Language::Russian),
                error.localize(self.language),
            )),
        }
    }
}

/// Таблицы веб-страницы для запроса. Окно читает страницы тем же разбором.
pub fn page_tables(data: &[u8]) -> Vec<PageTable> {
    let pages = ro_html::page_tables(data).into_iter();
    pages
        .map(|own| PageTable {
            caption: own.caption,
            id: own.id,
            class: own.class,
            rows: own.rows,
            has_header: own.has_header,
        })
        .collect()
}

/// Таблицы файла PDF для запроса.
pub fn pdf_tables(data: &[u8], request: &PdfRequest) -> Result<Vec<PdfTable>, Fault> {
    let options = ro_pdf_format::TableOptions {
        first: request.first,
        last: request.last,
        joins_pages: request.joins_pages,
        needs_borders: request.needs_borders,
    };
    let opened = ro_pdf_format::PdfFile::open(data, Default::default());
    let found = opened.and_then(|(file, _)| file.tables(&options));
    let found = found.map_err(|error| {
        Fault::format(
            error.localize(Language::Russian),
            error.localize(Language::English),
        )
    })?;
    let table = |own: ro_pdf_format::FoundTable| PdfTable {
        first: own.first,
        last: own.last,
        is_page: own.is_page,
        rows: own.rows,
    };
    Ok(found.into_iter().map(table).collect())
}

/// Элементы веб-страницы по селекторам CSS для запроса.
pub fn select_page(
    data: &[u8],
    row: Option<&str>,
    columns: &[&str],
) -> Result<Vec<Vec<Option<PageNode>>>, Fault> {
    let rows = ro_html::select_rows(data, row, columns).map_err(|selector| {
        Fault::expression(
            format!("селектор CSS записан с ошибкой или не поддерживается: {selector}"),
            format!("the CSS selector is invalid or not supported: {selector}"),
        )
    })?;
    let node = |own: ro_html::PageNode| PageNode {
        text: own.text,
        attributes: own.attributes,
    };
    let rows = rows.into_iter();
    Ok(rows
        .map(|row| row.into_iter().map(|own| own.map(node)).collect())
        .collect())
}

/// `Таблица[Столбец]` или `'Моя таблица'[Столбец]`.
fn column(text: &str) -> Result<(String, String), CommandError> {
    let wrong = || CommandError::unknown_address(text);
    let (table, rest) = text.split_once('[').ok_or_else(wrong)?;
    let column = rest.strip_suffix(']').ok_or_else(wrong)?;
    let table = table.trim().trim_matches('\'');
    if table.is_empty() || column.is_empty() {
        return Err(wrong());
    }
    Ok((table.replace("''", "'"), column.replace("]]", "]")))
}

fn report(plan: &ReportPlan) -> Result<Report, CommandError> {
    let fields = |own: &[String]| -> Result<Vec<ReportField>, CommandError> {
        own.iter()
            .map(|text| column(text).map(|(table, column)| ReportField { table, column }))
            .collect()
    };
    let filters = plan
        .filters
        .iter()
        .map(|own| {
            column(&own.column).map(|(table, column)| ReportFilter {
                table,
                column,
                values: own.values.clone(),
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(Report {
        rows: fields(&plan.rows)?,
        columns: fields(&plan.columns)?,
        values: plan
            .values
            .iter()
            .map(|own| ReportValue {
                name: own.name.clone(),
                formula: own.formula.clone().unwrap_or_default(),
            })
            .collect(),
        filters,
        without_totals: plan.without_totals,
    })
}

fn line(cells: impl IntoIterator<Item = String>) -> String {
    let cells = cells.into_iter().map(|own| {
        if own.chars().count() > SHOWN_TEXT {
            own.chars().take(SHOWN_TEXT).chain(['…']).collect()
        } else {
            own
        }
    });
    cells.collect::<Vec<String>>().join(" | ")
}

/// Начало ответа текстом: по нему видно, что запрос вернул ожидаемое.
fn shown(grid: &QueryGrid, language: Language) -> String {
    let mut output = vec![line(grid.columns.iter().cloned())];
    for row in grid.rows.iter().take(SHOWN_ROWS) {
        output.push(line(row.iter().map(|(value, look)| {
            look.format(language).render(value, language, false).text
        })));
    }
    output.join("\n")
}

fn placed(
    scratch: &mut Scratch<Workbook>,
    loaded: Loaded,
    preview: &str,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let Loaded {
        edit,
        sheet,
        table,
        rows,
        errors,
    } = loaded;
    scratch.commit(edit)?;
    let name = scratch
        .model()
        .book
        .sheet(sheet)
        .map_or_else(String::new, |own| {
            ro_calc::syntax::quote_sheet(&own.name).to_string()
        });
    let mut after = if table.is_empty() {
        tr!(language, "Строк: {rows}", "Rows: {rows}")
    } else {
        tr!(
            language,
            "Таблица {table}, строк: {rows}",
            "Table {table}, rows: {rows}"
        )
    };
    if errors > 0 {
        after.push_str(&tr!(
            language,
            ". Ячеек с ошибками: {errors}",
            ". Cells with errors: {errors}"
        ));
    }
    if !preview.is_empty() {
        after.push('\n');
        after.push_str(preview);
    }
    Ok(vec![Change {
        at: name,
        after,
        ..Change::default()
    }])
}

pub(super) fn apply(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let never = || false;
    let done = |done: Result<SheetsTransaction, ro_sheets::EditError>| {
        done.map_err(|error| message(&error))
    };
    let (at, before, after, edit) = match edit {
        Edit::SetQuery { name, text, over } => {
            let text = match (text, over) {
                (Some(text), None) => text.clone(),
                (None, Some(over)) => book.query_over(over).map_err(|error| message(&error))?,
                _ => {
                    return Err(CommandError::invalid(&ro_i18n::Phrase::new(
                        "укажите text или over, но не оба поля",
                        "provide either text or over, not both",
                    )));
                }
            };
            let before = book
                .query(name)
                .map_or_else(String::new, |own| own.text.clone());
            let edit = done(book.set_query(name, &text))?;
            (name.clone(), before, text, edit)
        }
        Edit::RenameQuery { at, name } => (
            at.clone(),
            at.clone(),
            name.clone(),
            done(book.rename_query(at, name))?,
        ),
        Edit::RemoveQuery { at } => (
            at.clone(),
            book.query(at)
                .map_or_else(String::new, |own| own.text.clone()),
            String::new(),
            done(book.remove_query(at))?,
        ),
        Edit::LoadQuery {
            at, sheet, inputs, ..
        } => {
            let access = Inputs {
                files: inputs,
                language,
            };
            let run = book
                .run_query(at, None, &access, &never)
                .map_err(|error| message(&error))?;
            let loaded = book
                .load_query(at, sheet.as_deref(), &access, &never)
                .map_err(|error| message(&error))?;
            return placed(scratch, loaded, &shown(&run.grid, language), language);
        }
        Edit::RefreshQueries { inputs, .. } => {
            let access = Inputs {
                files: inputs,
                language,
            };
            let (edit, count) = book
                .refresh_queries(&access, &never)
                .map_err(|error| message(&error))?;
            let after = tr!(
                language,
                "Обновлено запросов: {count}",
                "Queries refreshed: {count}"
            );
            (String::new(), String::new(), after, edit)
        }
        Edit::SetModelTable {
            name,
            sheet,
            query,
            formula,
            date_column,
        } => {
            let source = match (sheet, query, formula) {
                (Some(own), None, None) => TableSource::Sheet(own.clone()),
                (None, Some(own), None) => TableSource::Query(own.clone()),
                (None, None, Some(own)) => TableSource::Formula(own.clone()),
                _ => {
                    return Err(CommandError::invalid(&ro_i18n::Phrase::new(
                        "укажите один источник: sheet, query или formula",
                        "provide exactly one source: sheet, query or formula",
                    )));
                }
            };
            let after = [sheet, query, formula]
                .into_iter()
                .flatten()
                .next()
                .cloned()
                .unwrap_or_default();
            let edit = done(book.set_model_table(name, source, date_column.clone()))?;
            (name.clone(), String::new(), after, edit)
        }
        Edit::UsePowerPivot {} => {
            let edit = done(book.use_power_pivot())?;
            let after = edit.operations.iter().find_map(|own| match own {
                ro_sheets::Operation::SetSources(sources) => {
                    let model = &sources.definition;
                    let (tables, measures) = (model.tables.len(), model.measures.len());
                    Some(tr!(
                        language,
                        "Таблиц в модели: {tables}, мер: {measures}",
                        "Tables in the model: {tables}, measures: {measures}"
                    ))
                }
                _ => None,
            });
            (
                String::new(),
                String::new(),
                after.unwrap_or_default(),
                edit,
            )
        }
        Edit::RemoveModelTable { at } => (
            at.clone(),
            at.clone(),
            String::new(),
            done(book.remove_model_table(at))?,
        ),
        Edit::SetModelColumn {
            at,
            name,
            formula,
            sort_by,
        } => {
            let place = format!("{at}[{name}]");
            if let Some(by) = sort_by {
                if formula.is_some() {
                    return Err(CommandError::invalid(&ro_i18n::Phrase::new(
                        "formula и sort_by задаются отдельными операциями",
                        "set formula and sort_by in separate operations",
                    )));
                }
                let wanted = Some(by.as_str()).filter(|own| !own.trim().is_empty());
                let edit = done(book.sort_model_column(at, name, wanted))?;
                (place, String::new(), by.clone(), edit)
            } else {
                let edit = done(book.set_model_column(at, name, formula.as_deref()))?;
                (
                    place,
                    String::new(),
                    formula.clone().unwrap_or_default(),
                    edit,
                )
            }
        }
        Edit::SetMeasure {
            at,
            name,
            formula,
            format,
        } => {
            let known = book.data_model().measure(name);
            let before = known.map_or_else(String::new, |own| own.formula.clone());
            let measure = Measure {
                name: name.trim().to_owned(),
                table: at.clone(),
                formula: formula.clone(),
                format: format.clone().unwrap_or_default(),
            };
            let edit = done(book.set_measure(name, Some(measure)))?;
            (format!("[{name}]"), before, formula.clone(), edit)
        }
        Edit::RemoveMeasure { at } => {
            let known = book.data_model().measure(at);
            let before = known.map_or_else(String::new, |own| own.formula.clone());
            let edit = done(book.set_measure(at, None))?;
            (format!("[{at}]"), before, String::new(), edit)
        }
        Edit::SetKpi {
            at,
            goal,
            low,
            high,
            lower_is_better,
        } => {
            let known = book.data_model().kpi(at);
            let before = known.map_or_else(String::new, |own| own.goal.clone());
            let kpi = Kpi {
                measure: at.clone(),
                goal: goal.clone(),
                low: *low,
                high: *high,
                is_lower_better: *lower_is_better,
                status: None,
            };
            let edit = done(book.set_kpi(at, Some(kpi)))?;
            (format!("[{at}]"), before, goal.clone(), edit)
        }
        Edit::RemoveKpi { at } => {
            let known = book.data_model().kpi(at);
            let before = known.map_or_else(String::new, |own| own.goal.clone());
            let edit = done(book.set_kpi(at, None))?;
            (format!("[{at}]"), before, String::new(), edit)
        }
        Edit::SetRelation {
            from,
            to,
            inactive,
            both_ways,
        } => {
            let relation = Relation {
                from: column(from)?,
                to: column(to)?,
                is_active: !inactive,
                both_ways: *both_ways,
            };
            let edit = done(book.set_relation(relation))?;
            (from.clone(), String::new(), to.clone(), edit)
        }
        Edit::RemoveRelation { from, to } => {
            let edit = done(book.remove_relation(&column(from)?, &column(to)?))?;
            (from.clone(), to.clone(), String::new(), edit)
        }
        Edit::ModelReport {
            name, plan, inputs, ..
        } => {
            let access = Inputs {
                files: inputs,
                language,
            };
            let loaded = book
                .add_report(name, &report(plan)?, &access, &never)
                .map_err(|error| message(&error))?;
            return placed(scratch, loaded, "", language);
        }
        Edit::RefreshModel { inputs, .. } => {
            let access = Inputs {
                files: inputs,
                language,
            };
            let (edit, done) = book
                .refresh_model(&access, &never)
                .map_err(|error| message(&error))?;
            (String::new(), String::new(), done.localize(language), edit)
        }
        Edit::LoadDax {
            name, text, inputs, ..
        } => {
            let access = Inputs {
                files: inputs,
                language,
            };
            let grid = book
                .run_dax(text, &access, &never)
                .map_err(|error| message(&error))?;
            let loaded = book
                .load_grid(&grid, name, name, &never)
                .map_err(|error| message(&error))?;
            return placed(scratch, loaded, &shown(&grid, language), language);
        }
        _ => return Ok(Vec::new()),
    };
    scratch.commit(edit)?;
    Ok(vec![Change {
        at,
        before,
        after,
        ..Change::default()
    }])
}

/// Таблицы, связи и меры модели для inspect.
pub(super) fn outline(book: &Workbook) -> Vec<Item> {
    let model = book.data_model();
    let mut output = Vec::new();
    for table in &model.tables {
        let (kind, source) = match &table.source {
            TableSource::Sheet(own) => ("sheet", own),
            TableSource::Query(own) => ("query", own),
            TableSource::Formula(own) => ("formula", own),
            TableSource::Stored(own) => ("power_pivot", own),
        };
        let columns: Vec<Json> = table
            .columns
            .iter()
            .map(|own| json!({"name": own.name, "formula": own.formula}))
            .collect();
        let sorted: Vec<Json> = table
            .sorted
            .iter()
            .map(|own| json!({"name": own.column, "sort_by": own.by}))
            .collect();
        output.push(
            Item::new(table.name.clone(), "model_table", &table.name)
                .with(kind, source.as_str())
                .maybe("date_column", table.date_column.clone())
                .maybe("columns", (!columns.is_empty()).then(|| json!(columns)))
                .maybe("sorted", (!sorted.is_empty()).then(|| json!(sorted))),
        );
    }
    for own in &model.relations {
        let place = |(table, column): &(String, String)| format!("{table}[{column}]");
        output.push(
            Item::new(place(&own.from), "relation", place(&own.to))
                .maybe("inactive", (!own.is_active).then_some(true))
                .maybe("both_ways", own.both_ways.then_some(true)),
        );
    }
    for own in &model.measures {
        output.push(
            Item::new(format!("[{}]", own.name), "measure", &own.name)
                .with("table", own.table.as_str())
                .with("formula", own.formula.as_str())
                .maybe(
                    "format",
                    (!own.format.is_empty()).then(|| own.format.clone()),
                ),
        );
    }
    for own in &model.kpis {
        output.push(
            Item::new(format!("[{}]", own.measure), "kpi", &own.measure)
                .with("goal", own.goal.as_str())
                .with("low", own.low)
                .with("high", own.high)
                .maybe("lower_is_better", own.is_lower_better.then_some(true)),
        );
    }
    for own in &model.reports {
        if book.report_area(&own.area).is_some() {
            output.push(Item::new(own.area.clone(), "model_report", &own.area));
        }
    }
    output
}
