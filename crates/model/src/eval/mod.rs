//! Вычисление DAX: строки, таблицы, контекст строки и контекст фильтра.

mod bind;
mod calculate;
mod operators;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

pub(crate) use bind::Node;
pub(crate) use calculate::combinations_in;

use crate::context::{Context, Routes};
use crate::dataset::{Dataset, NONE, Place, SourceColumn};
use crate::fault::Fault;
use crate::scalar::{Key, Kind, Scalar};
use crate::syntax::{Expr, Query};

/// Вложенность вычислений. Меры могут ссылаться друг на друга.
const MAX_DEPTH: usize = 2_000;
const STACK: usize = 256 << 20;
const STOP_EVERY: u64 = 4_096;

pub(crate) type Out = Result<Val, Fault>;

/// Столбец таблицы DAX. `place` связывает его со столбцом модели.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Header {
    pub table: Option<Arc<str>>,
    pub name: Arc<str>,
    pub place: Option<Place>,
}

impl Header {
    /// Тот ли это столбец: место в модели точнее имени.
    pub fn fits(&self, place: Option<Place>, name: &str) -> bool {
        match (place, self.place) {
            (Some(a), Some(b)) => a == b,
            (Some(_), None) => false,
            (None, _) => crate::definition::same(&self.name, name),
        }
    }
}

pub(crate) type Line = Rc<[Scalar]>;

#[derive(Debug, Clone)]
pub(crate) enum Lines {
    /// Строки таблицы модели. `NONE` — пустая строка справочника.
    Base {
        table: usize,
        rows: Rc<Vec<u32>>,
    },
    Values(Rc<Vec<Line>>),
}

#[derive(Debug, Clone)]
pub(crate) struct Rel {
    pub columns: Rc<[Header]>,
    pub lines: Lines,
}

impl Rel {
    pub fn new(columns: Vec<Header>, lines: Vec<Line>) -> Self {
        Self {
            columns: columns.into(),
            lines: Lines::Values(Rc::new(lines)),
        }
    }

    pub fn base(data: &Dataset, table: usize, rows: Rc<Vec<u32>>) -> Self {
        let own = &data.tables[table];
        let columns = own.columns.iter().enumerate();
        Self {
            columns: columns
                .map(|(at, column)| Header {
                    table: Some(own.name.clone()),
                    name: column.name.clone(),
                    place: Some((table, at)),
                })
                .collect(),
            lines: Lines::Base { table, rows },
        }
    }

    pub fn len(&self) -> usize {
        match &self.lines {
            Lines::Base { rows, .. } => rows.len(),
            Lines::Values(lines) => lines.len(),
        }
    }

    pub fn line(&self, data: &Dataset, at: usize) -> Line {
        match &self.lines {
            Lines::Base { table, rows } => data.tables[*table]
                .columns
                .iter()
                .map(|column| column.value(rows[at]).clone())
                .collect(),
            Lines::Values(lines) => lines[at].clone(),
        }
    }

    pub fn cell(&self, data: &Dataset, at: usize, column: usize) -> Scalar {
        match &self.lines {
            Lines::Base { table, rows } => data.column((*table, column)).value(rows[at]).clone(),
            Lines::Values(lines) => lines[at][column].clone(),
        }
    }

    pub fn all_lines(&self, data: &Dataset) -> Vec<Line> {
        (0..self.len()).map(|at| self.line(data, at)).collect()
    }

    /// Та же таблица с выбранными строками.
    pub fn pick(&self, places: &[usize]) -> Self {
        Self {
            columns: self.columns.clone(),
            lines: match &self.lines {
                Lines::Base { table, rows } => Lines::Base {
                    table: *table,
                    rows: Rc::new(places.iter().map(|at| rows[*at]).collect()),
                },
                Lines::Values(lines) => Lines::Values(Rc::new(
                    places.iter().map(|at| lines[*at].clone()).collect(),
                )),
            },
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Val {
    Scalar(Scalar),
    Table(Rc<Rel>),
}

impl From<Scalar> for Val {
    fn from(value: Scalar) -> Self {
        Self::Scalar(value)
    }
}

impl From<Rel> for Val {
    fn from(value: Rel) -> Self {
        Self::Table(Rc::new(value))
    }
}

/// Строка, по которой идёт перебор.
#[derive(Debug, Clone)]
pub(crate) enum Current {
    Base { table: usize, row: u32 },
    Line { columns: Rc<[Header]>, values: Line },
}

/// Одно вычисление. Контексты меняются по ходу и возвращаются на место.
pub(crate) struct Eval<'a> {
    pub data: &'a Dataset,
    pub context: Rc<Context>,
    /// Контекст запроса для ALLSELECTED.
    pub selected: Rc<Context>,
    pub rows: Vec<Current>,
    /// Сколько внешних строк уже перешло в фильтр.
    pub transitioned: usize,
    variables: Vec<(Arc<str>, Val)>,
    /// Столбцы, по которым сейчас группирует SUMMARIZECOLUMNS.
    pub scope: Vec<Place>,
    /// Строки текущей группы GROUPBY.
    pub group: Option<Rc<Rel>>,
    /// Столбцы, которые свёрнуты в текущей строке подытога. Вне SUMMARIZE их нет.
    pub rolled: Option<Vec<Header>>,
    measures: HashMap<usize, Rc<Node>>,
    /// Меры из DEFINE. Их номера идут после мер модели.
    extra: Vec<(Arc<str>, Expr)>,
    stop: &'a dyn Fn() -> bool,
    steps: u64,
    cells: u64,
    depth: usize,
}

impl<'a> Eval<'a> {
    pub fn new(data: &'a Dataset, stop: &'a dyn Fn() -> bool) -> Self {
        let context = Rc::new(Context::new(Rc::new(Routes::initial(data)), Vec::new()));
        Self {
            data,
            selected: context.clone(),
            context,
            rows: Vec::new(),
            transitioned: 0,
            variables: Vec::new(),
            scope: Vec::new(),
            group: None,
            rolled: None,
            measures: HashMap::new(),
            extra: Vec::new(),
            stop,
            steps: 0,
            cells: data.limits.cells,
            depth: 0,
        }
    }

    pub fn spend(&mut self, cells: usize) -> Result<(), Fault> {
        self.cells = self.cells.checked_sub(cells as u64).ok_or_else(|| {
            Fault::stop(
                "расчёт создаёт слишком много строк, сузьте отбор",
                "the evaluation creates too many rows, narrow the filters",
            )
        })?;
        self.tick()
    }

    pub fn tick(&mut self) -> Result<(), Fault> {
        self.steps += 1;
        if self.steps.is_multiple_of(STOP_EVERY) && (self.stop)() {
            return Err(Fault::stop(
                "расчёт отменён",
                "the evaluation was cancelled",
            ));
        }
        Ok(())
    }

    pub fn eval(&mut self, node: &Node) -> Out {
        self.tick()?;
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.depth -= 1;
            return Err(Fault::stop(
                "меры ссылаются друг на друга или вложены слишком глубоко",
                "the measures form a cycle or are nested too deeply",
            ));
        }
        let result = self.compute(node);
        self.depth -= 1;
        result
    }

    fn compute(&mut self, node: &Node) -> Out {
        Ok(match node {
            Node::Value(value) => value.clone().into(),
            Node::Column { place, table, name } => {
                self.column(*place, table.as_deref(), name, 0)?.into()
            }
            Node::Measure(index) => self.measure(*index)?,
            // Пустую строку справочника добавляют только VALUES и ALL.
            Node::Table(table) => self.visible_table(*table, false).into(),
            Node::Variable(name) => {
                let found = self.variables.iter().rev().find(|(own, _)| own == name);
                found
                    .map(|(_, value)| value.clone())
                    .ok_or_else(|| unknown_name(name))?
            }
            Node::Word(name) => return Err(unknown_name(name)),
            Node::Call(function, arguments) => return (function.call)(self, arguments),
            Node::Negative(inner) => {
                let value = self.value(inner)?.number()?;
                value
                    .map_or(Scalar::Blank, |own| Scalar::Number(-own))
                    .into()
            }
            Node::Not(inner) => Scalar::Logical(!self.value(inner)?.logical()?).into(),
            Node::Binary(operator, left, right) => {
                let left = self.value(left)?;
                if let Some(answer) = operators::early(*operator, &left)? {
                    return Ok(answer.into());
                }
                let right = self.value(right)?;
                operators::binary(*operator, &left, &right)?.into()
            }
            Node::In(left, right) => {
                let wanted: Vec<Scalar> = match &**left {
                    Node::Tuple(items) => items
                        .iter()
                        .map(|item| self.value(item))
                        .collect::<Result<_, _>>()?,
                    other => vec![self.value(other)?],
                };
                let rel = self.table(right)?;
                if rel.columns.len() != wanted.len() {
                    return Err(wrong_width(wanted.len(), rel.columns.len()));
                }
                let found = (0..rel.len()).any(|at| {
                    (0..wanted.len())
                        .all(|column| rel.cell(self.data, at, column).identical(&wanted[column]))
                });
                Scalar::Logical(found).into()
            }
            Node::Tuple(items) => {
                // Скобки с несколькими значениями допустимы только в наборах.
                return Err(Fault::new(
                    format!("набор из {} значений здесь не подходит", items.len()),
                    format!("a tuple of {} values is not allowed here", items.len()),
                ));
            }
            Node::Rows(items) => self.constructor(items)?.into(),
            Node::Variables(variables, body) => {
                let start = self.variables.len();
                let mut result = Ok(());
                for (name, node) in variables {
                    match self.eval(node) {
                        Ok(value) => self.variables.push((name.clone(), value)),
                        Err(fault) => {
                            result = Err(fault);
                            break;
                        }
                    }
                }
                let result = result.and_then(|()| self.eval(body));
                self.variables.truncate(start);
                return result;
            }
        })
    }

    fn constructor(&mut self, items: &[Node]) -> Result<Rel, Fault> {
        let mut lines: Vec<Line> = Vec::with_capacity(items.len());
        for item in items {
            let line: Vec<Scalar> = match item {
                Node::Tuple(parts) => parts
                    .iter()
                    .map(|part| self.value(part))
                    .collect::<Result<_, _>>()?,
                other => vec![self.value(other)?],
            };
            if lines.first().is_some_and(|first| first.len() != line.len()) {
                return Err(wrong_width(line.len(), lines[0].len()));
            }
            lines.push(line.into());
        }
        let width = lines.first().map_or(1, |line| line.len());
        let columns = (1..=width)
            .map(|at| {
                let name = if width == 1 {
                    "Value".to_owned()
                } else {
                    format!("Value{at}")
                };
                header(&name)
            })
            .collect();
        Ok(Rel::new(columns, lines))
    }

    /// Скалярное значение. Таблица из одной ячейки тоже подходит.
    pub fn value(&mut self, node: &Node) -> Result<Scalar, Fault> {
        match self.eval(node)? {
            Val::Scalar(value) => Ok(value),
            Val::Table(rel) if rel.columns.len() == 1 && rel.len() <= 1 => Ok(if rel.len() == 1 {
                rel.cell(self.data, 0, 0)
            } else {
                Scalar::Blank
            }),
            Val::Table(_) => Err(Fault::new(
                "вместо таблицы нужно одно значение",
                "a table of multiple values was supplied where a single value was expected",
            )),
        }
    }

    pub fn table(&mut self, node: &Node) -> Result<Rc<Rel>, Fault> {
        match self.eval(node)? {
            Val::Table(rel) => Ok(rel),
            Val::Scalar(_) => Err(Fault::new(
                "вместо значения нужна таблица",
                "a scalar value was supplied where a table expression was expected",
            )),
        }
    }

    /// Строки таблицы в текущем контексте.
    pub fn visible_table(&self, table: usize, with_blank: bool) -> Rel {
        let mut rows = self.context.visible(self.data, table);
        if with_blank && self.context.shows_blank(self.data, table) {
            Rc::make_mut(&mut rows).push(NONE);
        }
        Rel::base(self.data, table, rows)
    }

    /// Значение столбца в строке перебора. `skip` пропускает внутренние строки.
    pub fn column(
        &self,
        place: Option<Place>,
        table: Option<&str>,
        name: &str,
        skip: usize,
    ) -> Result<Scalar, Fault> {
        let found = self.rows.iter().rev().filter_map(|row| match row {
            Current::Base { table: own, row } => {
                let column = match place {
                    Some(place) => (place.0 == *own).then_some(place.1),
                    None if table.is_none() => self.data.tables[*own].column(name),
                    None => None,
                };
                column.map(|at| self.data.column((*own, at)).value(*row).clone())
            }
            Current::Line { columns, values } => columns
                .iter()
                .position(|own| match (place, own.place) {
                    (Some(a), Some(b)) => a == b,
                    (Some(_), None) => false,
                    (None, _) => {
                        crate::definition::same(&own.name, name)
                            && table.is_none_or(|table| {
                                own.table
                                    .as_ref()
                                    .is_some_and(|own| crate::definition::same(own, table))
                            })
                    }
                })
                .map(|at| values[at].clone()),
        });
        found.into_iter().nth(skip).ok_or_else(|| {
            let full = table.map_or_else(|| format!("[{name}]"), |own| format!("{own}[{name}]"));
            Fault::new(
                format!("для {full} нет текущей строки, нужна функция итога или перебора"),
                format!("a single value for column {full} cannot be determined"),
            )
        })
    }

    /// Перебирает строки: для каждой вызывает функцию в контексте строки.
    pub fn each(
        &mut self,
        rel: &Rel,
        mut call: impl FnMut(&mut Self, usize) -> Result<(), Fault>,
    ) -> Result<(), Fault> {
        for at in 0..rel.len() {
            self.tick()?;
            self.rows.push(match &rel.lines {
                Lines::Base { table, rows } => Current::Base {
                    table: *table,
                    row: rows[at],
                },
                Lines::Values(lines) => Current::Line {
                    columns: rel.columns.clone(),
                    values: lines[at].clone(),
                },
            });
            let result = call(self, at);
            self.rows.pop();
            result?;
        }
        Ok(())
    }

    /// Мера вычисляется как CALCULATE без условий: строки перебора становятся
    /// фильтром, а переменные и строки вызывающей формулы ей не видны.
    pub fn measure(&mut self, index: usize) -> Out {
        let node = self.bound_measure(index)?;
        let context = self.transition();
        let rows = std::mem::take(&mut self.rows);
        let variables = std::mem::take(&mut self.variables);
        let transitioned = std::mem::replace(&mut self.transitioned, 0);
        let context = std::mem::replace(&mut self.context, context);
        let result = self.eval(&node);
        self.context = context;
        self.transitioned = transitioned;
        self.variables = variables;
        self.rows = rows;
        result
    }

    /// Значение меры в текущем контексте одним числом или текстом.
    pub fn measure_value(&mut self, index: usize) -> Result<Scalar, Fault> {
        match self.measure(index)? {
            Val::Scalar(value) => Ok(value),
            Val::Table(rel) if rel.columns.len() == 1 && rel.len() == 1 => {
                Ok(rel.cell(self.data, 0, 0))
            }
            Val::Table(_) => Err(Fault::new(
                "мера вернула таблицу",
                "the measure returned a table",
            )),
        }
    }

    fn bound_measure(&mut self, index: usize) -> Result<Rc<Node>, Fault> {
        if let Some(node) = self.measures.get(&index) {
            return Ok(node.clone());
        }
        let known = self.data.measures.len();
        let (name, expr, home) = if index < known {
            let own = &self.data.measures[index];
            (
                own.name.clone(),
                own.expr.clone(),
                self.data.find(&own.table),
            )
        } else {
            let (name, expr) = &self.extra[index - known];
            (name.clone(), Ok(expr.clone()), None)
        };
        let node = expr
            .and_then(|expr| bind::bind_measure(self.data, &self.extra, &expr, home))
            .map_err(|fault| fault.at(&format!("[{name}]")))?;
        let node = Rc::new(node);
        self.measures.insert(index, node.clone());
        Ok(node)
    }

    pub fn bind(&self, expr: &Expr) -> Result<Node, Fault> {
        bind::bind(self.data, &self.extra, expr)
    }
}

pub(crate) fn header(name: &str) -> Header {
    Header {
        table: None,
        name: name.into(),
        place: None,
    }
}

pub(crate) fn unknown_name(name: &str) -> Fault {
    Fault::new(
        format!("имя {name} не найдено"),
        format!("the name '{name}' cannot be resolved"),
    )
}

pub(crate) fn wrong_width(given: usize, expected: usize) -> Fault {
    Fault::new(
        format!("столбцов {given}, нужно {expected}"),
        format!("the number of columns is {given}, expected {expected}"),
    )
}

/// Ключ строки для поиска повторов.
pub(crate) fn line_key(line: &[Scalar]) -> Vec<Key> {
    line.iter().map(Scalar::key).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnswerColumn {
    /// Таблица модели, если столбец пришёл из неё.
    pub table: Option<String>,
    pub name: String,
}

/// Таблица результата.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub columns: Vec<AnswerColumn>,
    pub rows: Vec<Vec<Scalar>>,
}

impl Answer {
    pub(crate) fn into_source(self) -> Vec<SourceColumn> {
        let mut columns: Vec<SourceColumn> = self
            .columns
            .into_iter()
            .map(|own| SourceColumn {
                name: own.name,
                kind: Kind::Any,
                values: Vec::with_capacity(self.rows.len()),
            })
            .collect();
        for row in self.rows {
            for (column, value) in columns.iter_mut().zip(row) {
                column.values.push(value);
            }
        }
        columns
    }
}

/// Вычисления рекурсивны, поэтому идут в потоке с большим стеком.
pub(crate) fn on_deep_stack<T: Send>(
    work: impl FnOnce() -> Result<T, Fault> + Send,
) -> Result<T, Fault> {
    let crash = || Fault::stop("расчёт прервался", "the evaluation was interrupted");
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("model".to_owned())
            .stack_size(STACK)
            .spawn_scoped(scope, work)
            .map_err(|_| crash())?
            .join()
            .map_err(|_| crash())?
    })
}

impl Dataset {
    /// Выполняет запрос `EVALUATE` или табличное выражение.
    pub fn query(&self, text: &str, stop: &(dyn Fn() -> bool + Sync)) -> Result<Answer, Fault> {
        let query = crate::syntax::query(text)?;
        on_deep_stack(|| run_plain(self, &query, stop))
    }

    /// Вычисляет формулу меры без отбора или с отбором по столбцам.
    pub fn evaluate(
        &self,
        text: &str,
        filters: &[(Place, Vec<Scalar>)],
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Scalar, Fault> {
        let expr = crate::syntax::expression(text)?;
        on_deep_stack(|| {
            let stop = || stop();
            let mut eval = Eval::new(self, &stop);
            eval.restrict(filters);
            let node = eval.bind(&expr)?;
            eval.value(&node)
        })
    }
}

pub(crate) fn run_plain(
    data: &Dataset,
    query: &Query,
    stop: &(dyn Fn() -> bool + Sync),
) -> Result<Answer, Fault> {
    let stop = || stop();
    let mut eval = Eval::new(data, &stop);
    eval.extra = query
        .measures
        .iter()
        .map(|(_, name, expr)| (name.clone(), expr.clone()))
        .collect();
    for (name, expr) in &query.variables {
        let node = bind::bind_with(data, &eval.extra, expr, &names(&eval.variables))?;
        let value = eval.eval(&node)?;
        eval.variables.push((name.clone(), value));
    }
    let known = names(&eval.variables);
    let node = bind::bind_with(data, &eval.extra, &query.table, &known)?;
    let rel = match eval.eval(&node)? {
        Val::Table(rel) => rel,
        Val::Scalar(value) => Rc::new(Rel::new(vec![header("Value")], vec![Rc::new([value])])),
    };
    let mut keys: Vec<(Vec<Scalar>, usize)> = (0..rel.len()).map(|at| (Vec::new(), at)).collect();
    for order in &query.order {
        let node = bind::bind_with(data, &eval.extra, &order.value, &known)?;
        eval.each(&rel, |eval, at| {
            keys[at].0.push(eval.value(&node)?);
            Ok(())
        })?;
    }
    keys.sort_by(|(a, x), (b, y)| {
        for ((a, b), order) in a.iter().zip(b).zip(&query.order) {
            let found = a.rank(b);
            if found.is_ne() {
                return if order.is_descending {
                    found.reverse()
                } else {
                    found
                };
            }
        }
        x.cmp(y)
    });
    Ok(Answer {
        columns: rel
            .columns
            .iter()
            .map(|own| AnswerColumn {
                table: own.table.as_ref().map(ToString::to_string),
                name: own.name.to_string(),
            })
            .collect(),
        rows: keys
            .into_iter()
            .map(|(_, at)| rel.line(data, at).to_vec())
            .collect(),
    })
}

fn names(variables: &[(Arc<str>, Val)]) -> Vec<Arc<str>> {
    variables.iter().map(|(name, _)| name.clone()).collect()
}

/// Значения вычисляемого столбца для каждой строки таблицы.
pub(crate) fn column(
    data: &Dataset,
    table: usize,
    expr: &Expr,
    stop: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<Scalar>, Fault> {
    let stop = || stop();
    let mut eval = Eval::new(data, &stop);
    let node = eval.bind(expr)?;
    let rel = eval.visible_table(table, false);
    let mut output = Vec::with_capacity(rel.len());
    eval.each(&rel, |eval, _| {
        output.push(eval.value(&node)?);
        Ok(())
    })?;
    Ok(output)
}
