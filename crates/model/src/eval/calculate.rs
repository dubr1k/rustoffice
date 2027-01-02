//! Смена контекста фильтра: CALCULATE, переход контекста, снятие отборов.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use super::{Current, Eval, Lines, Node, Rel, Val};
use crate::context::{Codes, Context, Filter, LinkState, Routes};
use crate::dataset::{NONE, Place};
use crate::fault::Fault;
use crate::scalar::{Kind, Scalar};

/// Что аргумент CALCULATE делает с контекстом.
enum Change {
    Clear(Vec<Place>),
    ClearAll,
    /// Вернуть отборы запроса на эти столбцы. `None` — на все.
    Selected(Option<Vec<Place>>),
    Add {
        filter: Filter,
        keeps: bool,
    },
    Link(usize, LinkState),
}

impl Eval<'_> {
    /// Отбор, заданный снаружи: срез, фильтр отчёта, строка и столбец сводной.
    pub fn restrict(&mut self, filters: &[(Place, Vec<Scalar>)]) {
        let filters = filters
            .iter()
            .map(|(place, values)| self.value_filter(*place, values.iter()))
            .collect();
        self.context = Rc::new(self.context.with(filters));
        self.selected = self.context.clone();
    }

    pub fn value_filter<'v>(
        &self,
        column: Place,
        values: impl IntoIterator<Item = &'v Scalar>,
    ) -> Filter {
        let own = self.data.column(column);
        let codes = values.into_iter().filter_map(|value| own.code(value));
        Filter::Values {
            column,
            codes: Rc::new(Codes::of(own.values.len(), codes)),
        }
    }

    /// Контекст, в который вошли строки перебора.
    pub fn transition(&self) -> Rc<Context> {
        let fresh = &self.rows[self.transitioned..];
        if fresh.is_empty() {
            return self.context.clone();
        }
        // Строка заменяет прежний отбор по своим столбцам: перебор ALL(…) видит
        // и те значения, которые внешний отбор скрыл.
        let mut context = self.context.with(self.context.filters.clone());
        for row in fresh {
            match row {
                Current::Base { table, row } => {
                    let rows = if *row == NONE {
                        Arc::new(vec![NONE])
                    } else {
                        self.data.tables[*table].twins(*row)
                    };
                    if !context.filters.is_empty() {
                        let places = context.columns(self.data, *table);
                        context.clear(self.data, &places);
                    }
                    context.filters.push(Filter::Rows {
                        table: *table,
                        rows,
                        removed: Vec::new(),
                    });
                }
                Current::Line { columns, values } => {
                    let places: Vec<Place> = columns.iter().filter_map(|own| own.place).collect();
                    context.clear(self.data, &places);
                    for (own, value) in columns.iter().zip(values.iter()) {
                        if let Some(place) = own.place {
                            context.filters.push(self.value_filter(place, [value]));
                        }
                    }
                }
            }
        }
        Rc::new(context)
    }

    /// Вычисляет выражение в контексте, изменённом условиями.
    pub fn calculate(&mut self, body: &Node, filters: &[Option<Node>]) -> Result<Val, Fault> {
        // Условия видят исходный контекст и строки перебора.
        let mut changes = Vec::new();
        for filter in filters.iter().flatten() {
            self.changes(filter, false, &mut changes)?;
        }
        let context = self.changed(changes);
        self.within(context, |eval| eval.eval(body))
    }

    /// Вычисляет выражение за готовый период и дополнительный отбор.
    pub fn calculate_over(
        &mut self,
        body: &Node,
        period: &Val,
        filter: Option<&Node>,
    ) -> Result<Val, Fault> {
        let mut changes = Vec::new();
        if let Val::Table(rel) = period
            && let Some(filter) = self.table_filter(rel)
        {
            changes.push(Change::Add {
                filter,
                keeps: false,
            });
        }
        if let Some(filter) = filter {
            self.changes(filter, false, &mut changes)?;
        }
        let context = self.changed(changes);
        self.within(context, |eval| eval.eval(body))
    }

    /// Выполняет работу в другом контексте: строки перебора уже учтены в нём.
    pub fn within<T>(
        &mut self,
        context: Rc<Context>,
        work: impl FnOnce(&mut Self) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let context = std::mem::replace(&mut self.context, context);
        let transitioned = std::mem::replace(&mut self.transitioned, self.rows.len());
        let result = work(self);
        self.context = context;
        self.transitioned = transitioned;
        result
    }

    fn changed(&self, changes: Vec<Change>) -> Rc<Context> {
        let start = self.transition();
        let mut context = start.with(start.filters.clone());
        let mut links = context.routes.links.clone();
        for change in &changes {
            if let Change::Link(at, state) = change {
                // Включённая связь выключает другие между теми же таблицами.
                let ends = |at: usize| (self.data.links[at].from.0, self.data.links[at].to.0);
                if state.is_active && !links[*at].is_active {
                    for (other, link) in links.iter_mut().enumerate() {
                        if ends(other) == ends(*at) {
                            link.is_active = false;
                        }
                    }
                }
                links[*at] = *state;
            }
        }
        if links != context.routes.links {
            let routes = Rc::new(Routes::new(self.data, links));
            context = Context::new(routes, std::mem::take(&mut context.filters));
        }
        // Сначала снимаются отборы, затем добавляются новые.
        for change in &changes {
            match change {
                Change::ClearAll => context.filters.clear(),
                Change::Clear(places) => context.clear(self.data, places),
                Change::Selected(places) => {
                    let all: Vec<Filter> = self.selected.filters.clone();
                    match places {
                        None => context.filters = all,
                        Some(places) => {
                            context.clear(self.data, places);
                            // Из отбора по строкам или сочетаниям возвращаем
                            // только запрошенные столбцы.
                            let mut restored = self.selected.with(all);
                            let others: HashSet<_> = restored
                                .filters
                                .iter()
                                .flat_map(|filter| match filter {
                                    Filter::Values { column, .. } => vec![*column],
                                    Filter::Tuples { columns, .. } => columns.clone(),
                                    Filter::Rows { table, .. } => {
                                        restored.columns(self.data, *table)
                                    }
                                })
                                .filter(|place| !places.contains(place))
                                .collect();
                            restored.clear(self.data, &others.into_iter().collect::<Vec<_>>());
                            context.filters.extend(restored.filters);
                        }
                    }
                }
                _ => {}
            }
        }
        for change in &changes {
            if let Change::Add {
                filter,
                keeps: false,
            } = change
            {
                let places = self.covered(&context, filter);
                context.clear(self.data, &places);
            }
        }
        for change in changes {
            if let Change::Add { filter, .. } = change {
                context.filters.push(filter);
            }
        }
        let filters = std::mem::take(&mut context.filters);
        Rc::new(context.with(filters))
    }

    /// Столбцы, отбор по которым новый фильтр заменяет.
    fn covered(&self, context: &Context, filter: &Filter) -> Vec<Place> {
        match filter {
            Filter::Values { column, .. } => {
                // Отбор по дате календаря снимает отборы по году и месяцу.
                let table = &self.data.tables[column.0];
                let is_key = table.date_column == Some(column.1)
                    || (self.data.column(*column).kind == Kind::Date
                        && self.data.links.iter().any(|own| own.to == *column));
                if is_key {
                    (0..table.columns.len()).map(|at| (column.0, at)).collect()
                } else {
                    vec![*column]
                }
            }
            Filter::Tuples { columns, .. } => columns.clone(),
            Filter::Rows { table, .. } => context.columns(self.data, *table),
        }
    }

    fn changes(&mut self, node: &Node, keeps: bool, output: &mut Vec<Change>) -> Result<(), Fault> {
        if let Node::Call(function, arguments) = node {
            match function.name {
                "ALL" | "REMOVEFILTERS" | "ALLNOBLANKROW" | "ALLCROSSFILTERED" => {
                    output.push(if arguments.is_empty() {
                        Change::ClearAll
                    } else {
                        Change::Clear(self.places(arguments)?)
                    });
                    return Ok(());
                }
                "ALLEXCEPT" => {
                    output.push(Change::Clear(self.all_except(arguments)?));
                    return Ok(());
                }
                "ALLSELECTED" => {
                    output.push(Change::Selected(if arguments.is_empty() {
                        None
                    } else {
                        Some(self.places(arguments)?)
                    }));
                    return Ok(());
                }
                "KEEPFILTERS" => {
                    for inner in arguments.iter().flatten() {
                        self.changes(inner, true, output)?;
                    }
                    return Ok(());
                }
                "USERELATIONSHIP" | "CROSSFILTER" => {
                    output.push(self.link_change(function.name, arguments)?);
                    return Ok(());
                }
                "AND" if !node.is_table() => {
                    for inner in arguments.iter().flatten() {
                        self.changes(inner, keeps, output)?;
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
        // `a && b` по разным столбцам — два независимых условия.
        if let Node::Binary(crate::syntax::Operator::And, left, right) = node {
            self.changes(left, keeps, output)?;
            return self.changes(right, keeps, output);
        }
        let is_table = node.is_table()
            || matches!(node, Node::Variable(_) if matches!(self.eval(node)?, Val::Table(_)));
        let filter = if is_table {
            let rel = self.table(node)?;
            match self.table_filter(&rel) {
                Some(filter) => filter,
                // Таблица без столбцов модели ничего не отбирает, но пустая
                // таблица убирает все строки.
                None => return Ok(()),
            }
        } else {
            self.condition(node)?
        };
        output.push(Change::Add { filter, keeps });
        Ok(())
    }

    fn link_change(&self, name: &str, arguments: &[Option<Node>]) -> Result<Change, Fault> {
        let place = |at: usize| {
            arguments
                .get(at)
                .and_then(Option::as_ref)
                .and_then(Node::place)
        };
        let (Some(a), Some(b)) = (place(0), place(1)) else {
            return Err(Fault::new(
                format!("{name}: нужны два столбца"),
                format!("{name} expects two column references"),
            ));
        };
        let at = self
            .data
            .links
            .iter()
            .position(|own| (own.from, own.to) == (a, b) || (own.from, own.to) == (b, a))
            .ok_or_else(|| {
                Fault::new(
                    format!("{name}: между столбцами нет связи"),
                    format!("{name}: there is no relationship between the columns"),
                )
            })?;
        let old = self.context.routes.links[at];
        let word = arguments
            .get(2)
            .and_then(Option::as_ref)
            .and_then(Node::word)
            .unwrap_or("ONEWAY");
        let state = match (name, word) {
            ("USERELATIONSHIP", _) => LinkState {
                is_active: true,
                ..old
            },
            (_, "NONE") => LinkState {
                is_active: false,
                ..old
            },
            (_, "BOTH") => LinkState {
                both_ways: true,
                ..old
            },
            _ => LinkState {
                both_ways: false,
                ..old
            },
        };
        Ok(Change::Link(at, state))
    }

    /// Столбцы из аргументов ALL: таблица означает её расширенный набор.
    pub fn places(&self, arguments: &[Option<Node>]) -> Result<Vec<Place>, Fault> {
        let mut output = Vec::new();
        for node in arguments.iter().flatten() {
            match node {
                Node::Table(table) => output.extend(self.context.columns(self.data, *table)),
                Node::Column {
                    place: Some(place), ..
                } => output.push(*place),
                _ => {
                    return Err(Fault::new(
                        "нужна таблица или столбец модели",
                        "expected a table or a column of the model",
                    ));
                }
            }
        }
        Ok(output)
    }

    pub fn all_except(&self, arguments: &[Option<Node>]) -> Result<Vec<Place>, Fault> {
        let mut all = self.places(&arguments[..1])?;
        let kept = self.places(&arguments[1..])?;
        all.retain(|place| !kept.contains(place));
        Ok(all)
    }

    /// Логическое условие: `Товар[Цвет] = "красный"`.
    fn condition(&mut self, node: &Node) -> Result<Filter, Fault> {
        let mut columns = Vec::new();
        node.columns(&mut columns);
        let Some(first) = columns.first().copied() else {
            return Err(Fault::new(
                "в условии CALCULATE нет столбца модели",
                "the filter expression of CALCULATE refers to no column",
            ));
        };
        if columns.iter().any(|own| own.0 != first.0) {
            return Err(Fault::new(
                "условие CALCULATE обращается к столбцам разных таблиц, используйте FILTER",
                "the filter expression refers to columns of different tables, use FILTER",
            ));
        }
        let rel = self.combinations(&columns, true);
        let mut kept = Vec::new();
        self.each(&rel, |eval, at| {
            if eval.value(node)?.logical()? {
                kept.push(at);
            }
            Ok(())
        })?;
        let rel = rel.pick(&kept);
        self.table_filter(&rel)
            .ok_or_else(|| Fault::new("условие ничего не отбирает", "the filter selects nothing"))
    }

    /// Существующие сочетания столбцов одной таблицы без учёта отборов.
    pub fn combinations(&self, columns: &[Place], with_blank: bool) -> Rel {
        let empty = self.context.with(Vec::new());
        combinations_in(self, &empty, columns, with_blank)
    }

    /// Превращает таблицу в отбор. Столбцы без связи с моделью не участвуют.
    pub fn table_filter(&self, rel: &Rel) -> Option<Filter> {
        if let Lines::Base { table, rows } = &rel.lines {
            return Some(Filter::Rows {
                table: *table,
                rows: Arc::new((**rows).clone()),
                removed: Vec::new(),
            });
        }
        let known: Vec<(usize, Place)> = rel
            .columns
            .iter()
            .enumerate()
            .filter_map(|(at, own)| own.place.map(|place| (at, place)))
            .collect();
        match known[..] {
            [] => None,
            [(at, column)] => {
                let own = self.data.column(column);
                let codes =
                    (0..rel.len()).filter_map(|row| own.code(&rel.cell(self.data, row, at)));
                Some(Filter::Values {
                    column,
                    codes: Rc::new(Codes::of(own.values.len(), codes)),
                })
            }
            _ => {
                let rows: HashSet<Box<[u32]>> = (0..rel.len())
                    .filter_map(|row| {
                        known
                            .iter()
                            .map(|(at, place)| {
                                let value = rel.cell(self.data, row, *at);
                                self.data.column(*place).code(&value)
                            })
                            .collect()
                    })
                    .collect();
                Some(Filter::Tuples {
                    columns: known.iter().map(|(_, place)| *place).collect(),
                    rows: Rc::new(rows),
                })
            }
        }
    }
}

/// Различные сочетания столбцов одной таблицы среди видимых строк.
pub(crate) fn combinations_in(
    eval: &Eval<'_>,
    context: &Context,
    columns: &[Place],
    with_blank: bool,
) -> Rel {
    let data = eval.data;
    let headers = columns
        .iter()
        .map(|place| super::Header {
            table: Some(data.tables[place.0].name.clone()),
            name: data.column(*place).name.clone(),
            place: Some(*place),
        })
        .collect();
    if let [place] = columns {
        let codes = context.values(data, *place, with_blank);
        let values = &data.column(*place).values;
        let lines = codes
            .into_iter()
            .map(|code| Rc::from([values[code as usize].clone()]))
            .collect();
        return Rel::new(headers, lines);
    }
    let Some(first) = columns.first() else {
        return Rel::new(headers, Vec::new());
    };
    let mut seen: HashSet<Vec<u32>> = HashSet::new();
    let mut lines = Vec::new();
    let mut rows = (*context.visible(data, first.0)).clone();
    if with_blank && context.shows_blank(data, first.0) {
        rows.push(NONE);
    }
    for row in rows {
        let key: Vec<u32> = columns
            .iter()
            .map(|place| context.code(data, first.0, row, *place))
            .collect();
        if !seen.contains(&key) {
            lines.push(
                columns
                    .iter()
                    .zip(&key)
                    .map(|(place, code)| data.column(*place).values[*code as usize].clone())
                    .collect(),
            );
            seen.insert(key);
        }
    }
    Rel::new(headers, lines)
}
