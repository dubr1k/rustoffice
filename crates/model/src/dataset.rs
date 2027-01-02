//! Загруженные данные. Столбец хранит номера значений словаря, поэтому отбор
//! и группировка работают с номерами, а не с самими значениями.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use ro_i18n::Language;

use crate::definition::{Model, same};
use crate::eval;
use crate::fault::Fault;
use crate::scalar::{Key, Kind, Scalar};

/// Строка без пары в справочнике.
pub(crate) const NONE: u32 = u32::MAX;

/// Номер таблицы и столбца.
pub(crate) type Place = (usize, usize);

#[derive(Debug, Clone)]
pub struct Limits {
    /// Сколько строк и ячеек можно создать за один расчёт.
    pub cells: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self { cells: 200_000_000 }
    }
}

#[derive(Debug, Clone)]
pub struct SourceColumn {
    pub name: String,
    pub kind: Kind,
    pub values: Vec<Scalar>,
}

/// Строки одной таблицы модели, уже прочитанные с листа или из запроса.
#[derive(Debug, Clone)]
pub struct SourceTable {
    pub name: String,
    pub columns: Vec<SourceColumn>,
}

#[derive(Debug)]
pub(crate) struct Column {
    pub name: Arc<str>,
    pub kind: Kind,
    /// Номер значения для каждой строки.
    pub codes: Vec<u32>,
    /// Словарь. Номер 0 всегда у пустого значения.
    pub values: Vec<Scalar>,
    index: HashMap<Key, u32>,
    /// Строки по номеру значения.
    postings: OnceLock<Postings>,
    /// Место каждого значения, если порядок задаёт другой столбец.
    order: Option<Vec<u32>>,
}

#[derive(Debug)]
struct Postings {
    starts: Vec<u32>,
    rows: Vec<u32>,
}

impl Column {
    fn new(name: &str, kind: Kind, values: impl IntoIterator<Item = Scalar>) -> Self {
        let mut column = Self {
            name: name.into(),
            kind,
            codes: Vec::new(),
            values: vec![Scalar::Blank],
            index: HashMap::from([(Key::Blank, 0)]),
            postings: OnceLock::new(),
            order: None,
        };
        for value in values {
            let code = column.intern(value);
            column.codes.push(code);
        }
        if kind == Kind::Any {
            column.kind = column.guess();
        }
        column
    }

    fn intern(&mut self, value: Scalar) -> u32 {
        let next = self.values.len() as u32;
        let code = *self.index.entry(value.key()).or_insert(next);
        if code == next {
            self.values.push(value);
        }
        code
    }

    /// Общий тип непустых значений.
    fn guess(&self) -> Kind {
        let mut kinds = self.values[1..].iter().map(Scalar::kind);
        let Some(first) = kinds.next() else {
            return Kind::Any;
        };
        if kinds.all(|kind| kind == first) {
            first
        } else {
            Kind::Any
        }
    }

    pub fn code(&self, value: &Scalar) -> Option<u32> {
        self.index.get(&value.key()).copied()
    }

    /// Порядок значений столбца при показе.
    pub fn compare(&self, a: &Scalar, b: &Scalar) -> Ordering {
        let place = |value: &Scalar| {
            let code = self.code(value)?;
            self.order.as_ref()?.get(code as usize).copied()
        };
        match (place(a), place(b)) {
            (Some(a), Some(b)) => a.cmp(&b),
            _ => a.rank(b),
        }
    }

    /// Ставит значения в порядок столбца `by`. Если одному значению отвечают
    /// разные, берётся меньшее.
    fn ordered(&self, by: &Self) -> Vec<u32> {
        let mut keys: Vec<Option<&Scalar>> = vec![None; self.values.len()];
        for (row, code) in self.codes.iter().enumerate() {
            let value = by.value(row as u32);
            let key = &mut keys[*code as usize];
            if key.is_none_or(|known| value.rank(known).is_lt()) {
                *key = Some(value);
            }
        }
        let mut codes: Vec<usize> = (0..keys.len()).collect();
        codes.sort_by(|a, b| {
            let by_key = match (keys[*a], keys[*b]) {
                (Some(a), Some(b)) => a.rank(b),
                (a, b) => a.is_some().cmp(&b.is_some()),
            };
            by_key.then_with(|| self.values[*a].rank(&self.values[*b]))
        });
        let mut places = vec![0; codes.len()];
        for (place, code) in codes.into_iter().enumerate() {
            places[code] = place as u32;
        }
        places
    }

    pub fn value(&self, row: u32) -> &Scalar {
        self.codes
            .get(row as usize)
            .map_or(&Scalar::Blank, |code| &self.values[*code as usize])
    }

    fn postings(&self) -> &Postings {
        self.postings.get_or_init(|| {
            let mut starts = vec![0u32; self.values.len() + 1];
            for code in &self.codes {
                starts[*code as usize + 1] += 1;
            }
            for at in 1..starts.len() {
                starts[at] += starts[at - 1];
            }
            let mut next = starts.clone();
            let mut rows = vec![0; self.codes.len()];
            for (row, code) in self.codes.iter().enumerate() {
                let place = &mut next[*code as usize];
                rows[*place as usize] = row as u32;
                *place += 1;
            }
            Postings { starts, rows }
        })
    }

    /// Строки с этим значением по возрастанию.
    pub fn rows_of(&self, code: u32) -> &[u32] {
        let postings = self.postings();
        let code = code as usize;
        match (postings.starts.get(code), postings.starts.get(code + 1)) {
            (Some(start), Some(end)) => &postings.rows[*start as usize..*end as usize],
            _ => &[],
        }
    }
}

#[derive(Debug)]
pub(crate) struct Table {
    pub name: Arc<str>,
    pub columns: Vec<Column>,
    pub rows: usize,
    pub date_column: Option<usize>,
    /// Номер группы одинаковых строк и строки каждой группы.
    twins: OnceLock<Option<HashMap<u32, Arc<Vec<u32>>>>>,
}

impl Table {
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|own| same(&own.name, name))
    }

    /// Строки, неотличимые от заданной. Повторы в таблице фактов обычны, и
    /// переход контекста обязан захватить их все.
    pub fn twins(&self, row: u32) -> Arc<Vec<u32>> {
        let groups = self.twins.get_or_init(|| {
            let is_key = |column: &Column| column.values.len() > self.rows && self.rows > 0;
            if self.columns.iter().any(is_key) {
                return None;
            }
            let mut groups: HashMap<Vec<u32>, Vec<u32>> = HashMap::with_capacity(self.rows);
            for row in 0..self.rows {
                let key = self.columns.iter().map(|own| own.codes[row]).collect();
                groups.entry(key).or_default().push(row as u32);
            }
            let mut output = HashMap::new();
            for rows in groups.into_values().filter(|rows| rows.len() > 1) {
                let rows = Arc::new(rows);
                for row in rows.iter() {
                    output.insert(*row, rows.clone());
                }
            }
            Some(output)
        });
        groups
            .as_ref()
            .and_then(|groups| groups.get(&row).cloned())
            .unwrap_or_else(|| Arc::new(vec![row]))
    }
}

#[derive(Debug)]
pub(crate) struct Link {
    pub from: Place,
    pub to: Place,
    pub is_active: bool,
    pub both_ways: bool,
    /// Строка справочника для каждого номера значения ключа.
    pub target: Vec<u32>,
    /// Есть строки без пары: у справочника появляется пустая строка.
    pub has_orphans: bool,
}

/// Модель с данными, готовая к вычислениям.
#[derive(Debug)]
pub struct Dataset {
    pub(crate) tables: Vec<Table>,
    pub(crate) links: Vec<Link>,
    /// Меры модели, за ними цели и статусы показателей.
    pub(crate) measures: Vec<CompiledMeasure>,
    /// Имя показателя и номера мер: значение, цель, статус.
    pub(crate) kpis: Vec<(Arc<str>, [usize; 3])>,
    pub(crate) limits: Limits,
    pub(crate) now: f64,
    /// Язык названий месяцев и ошибок в тексте формата.
    pub(crate) language: Language,
}

#[derive(Debug)]
pub(crate) struct CompiledMeasure {
    pub name: Arc<str>,
    /// Таблица меры: к ней относится столбец без имени таблицы.
    pub table: String,
    pub format: String,
    pub expr: Result<crate::syntax::Expr, Fault>,
}

impl Dataset {
    /// Загружает таблицы и вычисляет столбцы и таблицы DAX.
    ///
    /// `now` — текущий серийный номер для TODAY и NOW.
    pub fn load(
        model: &Model,
        sources: Vec<SourceTable>,
        now: f64,
        language: Language,
        limits: Limits,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Self, Fault> {
        let mut dataset = Self {
            tables: Vec::new(),
            links: Vec::new(),
            measures: model
                .measures
                .iter()
                .map(|own| CompiledMeasure {
                    name: own.name.as_str().into(),
                    table: own.table.clone(),
                    format: own.format.clone(),
                    expr: crate::syntax::expression(&own.formula),
                })
                .collect(),
            kpis: Vec::new(),
            limits,
            now,
            language,
        };
        for own in &model.kpis {
            let Some(at) = dataset.measure(&own.measure) else {
                continue;
            };
            let format = dataset.measures[at].format.clone();
            let table = dataset.measures[at].table.clone();
            let next = dataset.measures.len();
            dataset.measures.push(CompiledMeasure {
                name: own.goal_name().into(),
                table: table.clone(),
                format,
                expr: crate::syntax::expression(&own.goal),
            });
            dataset.measures.push(CompiledMeasure {
                name: own.status_name().into(),
                table,
                format: String::new(),
                expr: crate::syntax::expression(&own.status_formula()),
            });
            let name = dataset.measures[at].name.clone();
            dataset.kpis.push((name, [at, next, next + 1]));
        }
        for source in sources {
            dataset.add(source)?;
        }
        eval::on_deep_stack(|| dataset.compute(model, stop))?;
        Ok(dataset)
    }

    fn add(&mut self, source: SourceTable) -> Result<(), Fault> {
        if self.find(&source.name).is_some() {
            return Err(Fault::new(
                format!("таблица {} добавлена дважды", source.name),
                format!("the table {} is added twice", source.name),
            ));
        }
        let rows = source.columns.first().map_or(0, |own| own.values.len());
        if source.columns.iter().any(|own| own.values.len() != rows) {
            return Err(Fault::new(
                format!("в таблице {} столбцы разной длины", source.name),
                format!("the columns of {} have different lengths", source.name),
            ));
        }
        let columns = source
            .columns
            .into_iter()
            .map(|own| Column::new(&own.name, own.kind, own.values))
            .collect();
        self.tables.push(Table {
            name: source.name.as_str().into(),
            columns,
            rows,
            date_column: None,
            twins: OnceLock::new(),
        });
        Ok(())
    }

    /// Связи нужны вычисляемым столбцам, а связь может опираться на
    /// вычисляемый столбец. Поэтому повторяем, пока что-то получается.
    fn compute(&mut self, model: &Model, stop: &(dyn Fn() -> bool + Sync)) -> Result<(), Fault> {
        let mut tables: Vec<_> = model
            .tables
            .iter()
            .filter_map(|own| match &own.source {
                crate::TableSource::Formula(formula) => Some((own.name.as_str(), formula)),
                _ => None,
            })
            .collect();
        let mut columns: Vec<_> = model
            .tables
            .iter()
            .flat_map(|table| table.columns.iter().map(move |own| (&*table.name, own)))
            .collect();
        loop {
            self.connect(model, false)?;
            let before = tables.len() + columns.len();
            let mut last = None;
            let mut index = 0;
            while index < tables.len() {
                let (name, formula) = tables[index];
                let result = crate::syntax::query(formula)
                    .and_then(|query| eval::run_plain(self, &query, stop));
                match result {
                    Ok(answer) => {
                        self.add(SourceTable {
                            name: name.to_owned(),
                            columns: answer.into_source(),
                        })?;
                        tables.remove(index);
                    }
                    Err(fault) if fault.is_final => return Err(fault),
                    Err(fault) => {
                        last = Some(fault.at(name));
                        index += 1;
                    }
                }
            }
            let mut index = 0;
            while index < columns.len() {
                let (table, column) = columns[index];
                let place = format!("{table}[{}]", column.name);
                let values = self
                    .find(table)
                    .ok_or_else(|| unknown_table(table))
                    .and_then(|at| {
                        if self.tables[at].column(&column.name).is_some() {
                            return Err(Fault::stop(
                                "столбец с таким именем уже есть",
                                "a column with this name already exists",
                            ));
                        }
                        let expr = crate::syntax::expression(&column.formula)?;
                        Ok((at, eval::column(self, at, &expr, stop)?))
                    });
                match values {
                    Ok((at, values)) => {
                        let table = &mut self.tables[at];
                        table
                            .columns
                            .push(Column::new(&column.name, Kind::Any, values));
                        table.twins = OnceLock::new();
                        columns.remove(index);
                        self.connect(model, false)?;
                    }
                    Err(fault) if fault.is_final => return Err(fault.at(&place)),
                    Err(fault) => {
                        last = Some(fault.at(&place));
                        index += 1;
                    }
                }
            }
            let left = tables.len() + columns.len();
            if left == 0 {
                break;
            }
            // Ни одна формула больше не вычисляется: ошибка или цикл.
            if left == before {
                return Err(last.unwrap_or_else(|| {
                    Fault::new("формулы ссылаются друг на друга", "circular dependency")
                }));
            }
        }
        self.connect(model, true)?;
        for table in &model.tables {
            if let (Some(column), Some(at)) = (&table.date_column, self.find(&table.name)) {
                let place = self.tables[at].column(column);
                self.tables[at].date_column =
                    Some(place.ok_or_else(|| unknown_column(&table.name, column))?);
            }
            for own in &table.sorted {
                let Some(at) = self.find(&table.name) else {
                    continue;
                };
                let place = |name: &str| {
                    let place = self.tables[at].column(name);
                    place.ok_or_else(|| unknown_column(&table.name, name))
                };
                let (column, by) = (place(&own.column)?, place(&own.by)?);
                let columns = &mut self.tables[at].columns;
                columns[column].order = Some(columns[column].ordered(&columns[by]));
            }
        }
        Ok(())
    }

    /// Строит связи. Без `is_complete` пропускает те, чьих столбцов ещё нет.
    fn connect(&mut self, model: &Model, is_complete: bool) -> Result<(), Fault> {
        let mut links = Vec::new();
        for relation in &model.relations {
            let place = |(table, column): &(String, String)| -> Result<Place, Fault> {
                let at = self.find(table).ok_or_else(|| unknown_table(table))?;
                let place = self.tables[at].column(column);
                Ok((at, place.ok_or_else(|| unknown_column(table, column))?))
            };
            match (place(&relation.from), place(&relation.to)) {
                (Ok(from), Ok(to)) => links.push(self.link(relation, from, to)?),
                (Err(fault), _) | (_, Err(fault)) if is_complete => return Err(fault),
                _ => {}
            }
        }
        self.links = links;
        Ok(())
    }

    fn link(&self, relation: &crate::Relation, from: Place, to: Place) -> Result<Link, Fault> {
        let name = || {
            format!(
                "{}[{}] → {}[{}]",
                relation.from.0, relation.from.1, relation.to.0, relation.to.1
            )
        };
        if from.0 == to.0 {
            return Err(Fault::stop(
                "связь таблицы с самой собой невозможна",
                "a table cannot be related to itself",
            )
            .at(&name()));
        }
        let (many, one) = (
            &self.tables[from.0].columns[from.1],
            &self.tables[to.0].columns[to.1],
        );
        let mut by_code = vec![NONE; one.values.len()];
        for (row, code) in one.codes.iter().enumerate() {
            if *code == 0 {
                return Err(Fault::stop(
                    "в столбце ключей справочника есть пустые значения",
                    "the lookup key column contains blank values",
                )
                .at(&name()));
            }
            if std::mem::replace(&mut by_code[*code as usize], row as u32) != NONE {
                return Err(Fault::stop(
                    "в столбце ключей справочника значения повторяются",
                    "the lookup key column contains duplicate values",
                )
                .at(&name()));
            }
        }
        let target: Vec<u32> = many
            .values
            .iter()
            .map(|value| one.code(value).map_or(NONE, |code| by_code[code as usize]))
            .collect();
        let has_orphans = many.codes.iter().any(|code| target[*code as usize] == NONE);
        Ok(Link {
            from,
            to,
            is_active: relation.is_active,
            both_ways: relation.both_ways,
            target,
            has_orphans,
        })
    }

    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        self.tables.iter().position(|own| same(&own.name, name))
    }

    pub(crate) fn measure(&self, name: &str) -> Option<usize> {
        self.measures.iter().position(|own| same(&own.name, name))
    }

    pub(crate) fn column(&self, place: Place) -> &Column {
        &self.tables[place.0].columns[place.1]
    }

    /// Таблицы и столбцы для списка полей: имя, тип, число различных значений.
    pub fn fields(&self) -> impl Iterator<Item = (&str, usize, Vec<(&str, Kind, usize)>)> {
        self.tables.iter().map(|table| {
            let columns = table.columns.iter();
            let columns = columns
                .map(|own| (&*own.name, own.kind, own.values.len() - 1))
                .collect();
            (&*table.name, table.rows, columns)
        })
    }
}

pub(crate) fn unknown_table(name: &str) -> Fault {
    Fault::new(
        format!("таблица {name} не найдена в модели"),
        format!("cannot find table '{name}'"),
    )
}

pub(crate) fn unknown_column(table: &str, name: &str) -> Fault {
    Fault::new(
        format!("столбец {name} не найден в таблице {table}"),
        format!("column '{name}' in table '{table}' cannot be found"),
    )
}
