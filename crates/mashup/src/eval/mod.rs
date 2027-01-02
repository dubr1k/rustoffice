mod operators;
mod scope;
mod types;

use std::sync::{Arc, Weak};

pub(crate) use operators::{appended as appended_tables, arithmetic, merged};
pub(crate) use scope::Env;
use scope::Scope;

use ro_i18n::Language;

use crate::culture::Culture;
use crate::fault::{Fault, Later};
use crate::host::Host;
use crate::kind::Kind;
use crate::library;
use crate::syntax::{Binary, Expr, Item, Lambda, TypeExpr};
use crate::table::{Names, Table};
use crate::value::{Cell, Function, Record, Value};

/// Вложенность вычислений. Стек рабочего потока рассчитан на неё с запасом.
const MAX_DEPTH: usize = 6_000;
/// Через сколько шагов спрашивать, не отменён ли расчёт.
const STOP_EVERY: u64 = 1_024;

pub struct Eval<'a> {
    pub(crate) host: &'a dyn Host,
    pub(crate) culture: &'static Culture,
    pub(crate) language: Language,
    stop: &'a dyn Fn() -> bool,
    steps: u64,
    depth: usize,
    /// Сколько ячеек ещё можно создать.
    cells: u64,
    kept: Vec<Weak<Scope>>,
    /// Данные, которые читает формат `BinaryFormat.*`.
    pub(crate) reader: Option<library::Reader>,
}

impl<'a> Eval<'a> {
    pub(crate) fn new(
        host: &'a dyn Host,
        culture: &'static Culture,
        language: Language,
        cells: u64,
        stop: &'a dyn Fn() -> bool,
    ) -> Self {
        Self {
            host,
            culture,
            language,
            stop,
            steps: 0,
            depth: 0,
            cells,
            kept: Vec::new(),
            reader: None,
        }
    }

    fn keep(&mut self, scope: Weak<Scope>) {
        self.kept.push(scope);
    }

    pub(crate) fn release(&mut self) {
        for scope in std::mem::take(&mut self.kept) {
            if let Some(scope) = scope.upgrade() {
                scope.release();
            }
        }
    }

    /// Учитывает созданные ячейки и проверяет отмену.
    pub(crate) fn spend(&mut self, cells: usize) -> Result<(), Fault> {
        self.cells = self.cells.checked_sub(cells as u64).ok_or_else(|| {
            Fault::stop(
                "запрос создаёт слишком много ячеек, отберите меньше строк",
                "the query creates too many cells, select fewer rows",
            )
        })?;
        self.tick()
    }

    pub(crate) fn tick(&mut self) -> Result<(), Fault> {
        self.steps += 1;
        if self.steps.is_multiple_of(STOP_EVERY) && (self.stop)() {
            return Err(Fault::stop(
                "расчёт отменён",
                "the evaluation was cancelled",
            ));
        }
        Ok(())
    }

    pub(crate) fn eval(&mut self, expr: &Expr, env: &Env) -> Cell {
        self.tick()?;
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.depth -= 1;
            return Err(Fault::stop(
                "слишком глубокая рекурсия",
                "the recursion is too deep",
            ));
        }
        let result = self.compute(expr, env);
        self.depth -= 1;
        result
    }

    /// Вычисляет выражение из текста: ему видны только переданные имена.
    pub(crate) fn eval_with(&mut self, expr: &Expr, names: Vec<(Arc<str>, Value)>) -> Cell {
        let scope = Env::default().with_values(names);
        self.eval(expr, &scope)
    }

    /// Ошибку элемента оставляет в элементе, а отмену передаёт дальше.
    fn cell(&mut self, expr: &Expr, env: &Env) -> Result<Cell, Fault> {
        contained(self.eval(expr, env))
    }

    fn compute(&mut self, expr: &Expr, env: &Env) -> Cell {
        Ok(match expr {
            Expr::Null => Value::Null,
            Expr::Logical(value) => Value::Logical(*value),
            Expr::Number(value) => Value::Number(*value),
            Expr::Text(text) => Value::Text(text.clone()),
            Expr::Name(name) => return self.name(name, env),
            Expr::List(items) => return self.list(items, env),
            Expr::Record(fields) => {
                let scope = env.with_bindings(fields.clone());
                let mut cells = Vec::with_capacity(fields.len());
                for at in 0..fields.len() {
                    cells.push(contained(scope.force(at, self))?);
                }
                let names = fields.iter().map(|(name, _)| name.clone()).collect();
                Value::Record(Record {
                    names: Names::new(names)?,
                    cells: cells.into(),
                })
            }
            Expr::Let(steps, body) => {
                let scope = env.with_bindings(steps.clone());
                return self.eval(body, &scope);
            }
            Expr::If(test, yes, no) => {
                let branch = if self.condition(test, env)? { yes } else { no };
                return self.eval(branch, env);
            }
            Expr::Function(lambda) => {
                Value::Function(Function::Closure(lambda.clone(), env.clone()))
            }
            Expr::Unary(operator, value) => {
                let value = self.eval(value, env)?;
                return operators::unary(*operator, &value);
            }
            Expr::Binary(operator, left, right) => {
                return self.binary(*operator, left, right, env);
            }
            Expr::Is(value, kind) => {
                let value = self.eval(value, env)?;
                Value::Logical(self.kind(kind, env)?.accepts(&value))
            }
            Expr::As(value, kind) => {
                let value = self.eval(value, env)?;
                return ascribed(value, &self.kind(kind, env)?);
            }
            // Метаданные описывают параметры запроса и на данные не влияют.
            Expr::Meta(value, _) => return self.eval(value, env),
            Expr::Call(function, arguments) => {
                let function = self.eval(function, env)?;
                let mut values = Vec::with_capacity(arguments.len());
                for argument in arguments {
                    values.push(self.eval(argument, env)?);
                }
                return self.call(&function, &values);
            }
            Expr::Field {
                target,
                name,
                is_optional,
            } => {
                let target = self.eval(target, env)?;
                let cell = field(&target, name, *is_optional);
                return self.ready(cell);
            }
            Expr::Project {
                target,
                names,
                is_optional,
            } => {
                let target = self.eval(target, env)?;
                return project(&target, names, *is_optional);
            }
            Expr::Index {
                target,
                index,
                is_optional,
            } => {
                let target = self.eval(target, env)?;
                let index = self.eval(index, env)?;
                return element(&target, &index, *is_optional);
            }
            Expr::Try {
                body,
                otherwise,
                catch,
            } => {
                let result = self.cell(body, env)?;
                return self.attempt(result, otherwise.as_deref(), catch.as_deref(), env);
            }
            Expr::Error(value) => {
                let value = self.eval(value, env)?;
                return Err(raised(&value)?);
            }
            Expr::Type(kind) => Value::Type(self.kind(kind, env)?),
            Expr::Ellipsis => {
                return Err(Fault::expression(
                    "вместо ... нужно выражение",
                    "the value was not specified",
                ));
            }
        })
    }

    fn name(&mut self, name: &str, env: &Env) -> Cell {
        if let Some(found) = env.find(name, self) {
            return found;
        }
        if name == "#shared" {
            return library::all();
        }
        if name == "Culture.Current" {
            return Ok(Value::text(self.culture.tag));
        }
        library::find(name).ok_or_else(|| {
            if name.contains('.') {
                return Fault::expression(
                    format!("функция {name} не поддерживается"),
                    format!("the function '{name}' is not supported"),
                );
            }
            Fault::expression(
                format!("имя {name} не найдено"),
                format!("the name '{name}' wasn't recognized"),
            )
        })
    }

    fn list(&mut self, items: &[Item], env: &Env) -> Cell {
        let mut cells = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Item::One(item) => cells.push(self.cell(item, env)?),
                Item::Range(first, last) => {
                    let (first, last) = (self.eval(first, env)?, self.eval(last, env)?);
                    let mut add = |value| -> Result<(), Fault> {
                        self.spend(1)?;
                        cells.push(Ok(value));
                        Ok(())
                    };
                    match (&first, &last) {
                        (Value::Number(first), Value::Number(last)) => {
                            let mut at = *first;
                            while at <= *last {
                                add(Value::Number(at))?;
                                at += 1.0;
                            }
                        }
                        (Value::Text(first), Value::Text(last)) => {
                            let single = |text: &str| {
                                let mut letters = text.chars();
                                letters.next().filter(|_| letters.next().is_none())
                            };
                            let (Some(first), Some(last)) = (single(first), single(last)) else {
                                return Err(wrong_range());
                            };
                            for letter in first..=last {
                                add(Value::text(letter.to_string()))?;
                            }
                        }
                        (Value::Date(first), Value::Date(last)) => {
                            for day in *first..=*last {
                                add(Value::Date(day))?;
                            }
                        }
                        _ => return Err(wrong_range()),
                    }
                }
            }
        }
        Ok(Value::List(cells.into()))
    }

    pub(crate) fn condition(&mut self, test: &Expr, env: &Env) -> Result<bool, Fault> {
        let value = self.eval(test, env)?;
        logical(&value)
    }

    fn binary(&mut self, operator: Binary, left: &Expr, right: &Expr, env: &Env) -> Cell {
        let first = self.eval(left, env)?;
        match operator {
            Binary::Coalesce => {
                return if first.is_null() {
                    self.eval(right, env)
                } else {
                    Ok(first)
                };
            }
            Binary::And | Binary::Or => {
                let decides = operator == Binary::Or;
                if matches!(first, Value::Logical(value) if value == decides) {
                    return Ok(first);
                }
                if !matches!(first, Value::Logical(_) | Value::Null) {
                    return Err(wrong_logical(&first));
                }
                let second = self.eval(right, env)?;
                return match second {
                    Value::Logical(value) if value == decides => Ok(second),
                    Value::Logical(_) if first.is_null() => Ok(Value::Null),
                    Value::Logical(_) | Value::Null => Ok(second),
                    _ => Err(wrong_logical(&second)),
                };
            }
            _ => {}
        }
        let second = self.eval(right, env)?;
        operators::binary(operator, &first, &second, self)
    }

    fn attempt(
        &mut self,
        result: Cell,
        otherwise: Option<&Expr>,
        catch: Option<&Expr>,
        env: &Env,
    ) -> Cell {
        let fault = match result {
            Ok(value) if otherwise.is_some() || catch.is_some() => return Ok(value),
            Ok(value) => {
                return Ok(Value::Record(Record::new(vec![
                    ("HasError".into(), Ok(Value::Logical(false))),
                    ("Value".into(), Ok(value)),
                ])?));
            }
            Err(fault) => fault,
        };
        if let Some(otherwise) = otherwise {
            return self.eval(otherwise, env);
        }
        let record = self.fault_record(&fault)?;
        if let Some(catch) = catch {
            let handler = self.eval(catch, env)?;
            let takes = matches!(&handler, Value::Function(Function::Closure(lambda, _))
                if lambda.parameters.is_empty());
            let arguments: &[Value] = if takes { &[] } else { &[record] };
            return self.call(&handler, arguments);
        }
        Ok(Value::Record(Record::new(vec![
            ("HasError".into(), Ok(Value::Logical(true))),
            ("Error".into(), Ok(record)),
        ])?))
    }

    pub(crate) fn fault_record(&self, fault: &Fault) -> Cell {
        Ok(Value::Record(Record::new(vec![
            ("Reason".into(), Ok(Value::text(fault.reason()))),
            (
                "Message".into(),
                Ok(Value::text(fault.message(self.language))),
            ),
            ("Detail".into(), Ok(fault.detail().clone())),
        ])?))
    }

    pub(crate) fn call(&mut self, function: &Value, arguments: &[Value]) -> Cell {
        let Value::Function(function) = function else {
            return Err(Fault::expression(
                format!("значение типа {} нельзя вызвать", function.type_name()),
                format!("we cannot invoke a value of type {}", function.type_name()),
            ));
        };
        match function {
            Function::Closure(lambda, env) => self.apply(lambda, env, arguments),
            Function::Native(native) => {
                check_count(native.name, arguments.len(), native.least, native.most)?;
                self.tick()?;
                (native.call)(self, arguments)
            }
            Function::Bound(least, most, call) => {
                check_count("function", arguments.len(), *least, *most)?;
                self.tick()?;
                call(self, arguments)
            }
            Function::Format(call) => {
                check_count("function", arguments.len(), 1, 1)?;
                self.tick()?;
                call(self, arguments)
            }
        }
    }

    /// Тип функции, написанной в запросе.
    pub(crate) fn signature(&mut self, lambda: &Lambda, env: &Env) -> Result<Kind, Fault> {
        types::signature(self, lambda, env)
    }

    fn apply(&mut self, lambda: &Arc<Lambda>, env: &Env, arguments: &[Value]) -> Cell {
        let most = lambda.parameters.len();
        let least = lambda
            .parameters
            .iter()
            .filter(|own| !own.is_optional)
            .count();
        check_count("function", arguments.len(), least, most)?;
        let mut values = Vec::with_capacity(most);
        for (at, parameter) in lambda.parameters.iter().enumerate() {
            let value = arguments.get(at).cloned().unwrap_or_default();
            let value = match &parameter.kind {
                Some(kind) => {
                    let mut kind = self.kind(kind, env)?;
                    if parameter.is_optional {
                        kind = kind.nullable();
                    }
                    ascribed(value, &kind)?
                }
                None => value,
            };
            values.push((parameter.name.clone(), value));
        }
        let scope = env.with_values(values);
        let result = self.eval(&lambda.body, &scope)?;
        match &lambda.result {
            Some(kind) => ascribed(result, &self.kind(kind, env)?),
            None => Ok(result),
        }
    }

    fn kind(&mut self, expr: &TypeExpr, env: &Env) -> Result<Kind, Fault> {
        types::kind(self, expr, env)
    }
}

/// Отделяет ошибку данных, которая остаётся в ячейке, от остановки расчёта.
pub(crate) fn contained(cell: Cell) -> Result<Cell, Fault> {
    match cell {
        Err(fault) if fault.is_final() => Err(fault),
        cell => Ok(cell),
    }
}

fn check_count(name: &str, given: usize, least: usize, most: usize) -> Result<(), Fault> {
    if (least..=most).contains(&given) {
        return Ok(());
    }
    let expected = if least == most {
        least.to_string()
    } else if most == usize::MAX {
        format!("{least}+")
    } else {
        format!("{least}–{most}")
    };
    Err(Fault::expression(
        format!("{name}: передано аргументов {given}, нужно {expected}"),
        format!("{name}: {given} arguments were passed, expected {expected}"),
    ))
}

pub(crate) fn ascribed(value: Value, kind: &Kind) -> Cell {
    if kind.accepts(&value) {
        return Ok(value);
    }
    Err(Fault::expression(
        format!(
            "значение типа {} не подходит к типу {}",
            value.type_name(),
            kind.name()
        ),
        format!(
            "we cannot convert a value of type {} to type {}",
            value.type_name(),
            kind.name()
        ),
    ))
}

pub(crate) fn logical(value: &Value) -> Result<bool, Fault> {
    match value {
        Value::Logical(value) => Ok(*value),
        _ => Err(wrong_logical(value)),
    }
}

fn wrong_logical(value: &Value) -> Fault {
    Fault::expression(
        format!("вместо типа {} нужно true или false", value.type_name()),
        format!("we cannot convert type {} to logical", value.type_name()),
    )
}

fn wrong_range() -> Fault {
    Fault::expression(
        "границы диапазона .. должны быть числами, датами или одиночными знаками",
        "the bounds of a .. range must be numbers, dates or single characters",
    )
}

fn raised(value: &Value) -> Result<Fault, Fault> {
    Ok(match value {
        Value::Text(message) => Fault::raised("Expression.Error", message, Value::Null),
        Value::Record(record) => {
            let part = |name: &str| match record.get(name) {
                Some(cell) => cell.clone(),
                None => Ok(Value::Null),
            };
            let text = |value: Value, fallback: &str| match value {
                Value::Text(text) => text.to_string(),
                _ => fallback.to_owned(),
            };
            Fault::raised(
                &text(part("Reason")?, "Expression.Error"),
                &text(part("Message")?, ""),
                part("Detail")?,
            )
        }
        Value::Null => Fault::raised("Expression.Error", "", Value::Null),
        _ => {
            return Err(Fault::expression(
                "после error нужен текст или запись",
                "error expects a text or a record",
            ));
        }
    })
}

impl Eval<'_> {
    /// Читает отложенную таблицу базы или службы. Остальные значения не меняет.
    pub(crate) fn ready(&mut self, cell: Cell) -> Cell {
        let Some(request) = cell.as_ref().err().and_then(Fault::later) else {
            return cell;
        };
        match &**request {
            Later::Database(request) => {
                let table = self.host.read_database(request)?;
                self.spend(table.rows.len() * table.width())?;
                Ok(Value::Table(table))
            }
            Later::Feed(request) => library::read_feed(self, request),
        }
    }
}

pub(crate) fn field(target: &Value, name: &str, is_optional: bool) -> Cell {
    match target {
        Value::Record(record) => match record.get(name) {
            Some(cell) => cell.clone(),
            None if is_optional => Ok(Value::Null),
            None => Err(Fault::expression(
                format!("поле {name} не найдено в записи"),
                format!("the field '{name}' of the record wasn't found"),
            )
            .with_detail(target.clone())),
        },
        Value::Table(table) => match table.names.position(name) {
            Some(at) => Ok(Value::List(table.column(at).cloned().collect())),
            None if is_optional => Ok(Value::Null),
            None => Err(table.names.require(name).unwrap_err()),
        },
        Value::Null if is_optional => Ok(Value::Null),
        _ => Err(Fault::expression(
            format!("у значения типа {} нет поля {name}", target.type_name()),
            format!(
                "we cannot apply field access to the type {}",
                target.type_name()
            ),
        )),
    }
}

fn project(target: &Value, names: &[Arc<str>], is_optional: bool) -> Cell {
    match target {
        Value::Record(record) => {
            let mut fields = Vec::with_capacity(names.len());
            for name in names {
                let cell = match record.get(name) {
                    Some(cell) => cell.clone(),
                    None => Ok(field(target, name, is_optional)?),
                };
                fields.push((name.clone(), cell));
            }
            Ok(Value::Record(Record::new(fields)?))
        }
        Value::Table(table) => Ok(Value::Table(select_columns(table, names, is_optional)?)),
        Value::Null if is_optional => Ok(Value::Null),
        _ => Err(field(target, &names[0], false).unwrap_err()),
    }
}

/// Столбцы в заданном порядке. Недостающие при `fills` заполняются `null`.
pub(crate) fn select_columns(
    table: &Table,
    names: &[Arc<str>],
    fills: bool,
) -> Result<Table, Fault> {
    let mut places = Vec::with_capacity(names.len());
    for name in names {
        places.push(match table.names.position(name) {
            Some(at) => Some(at),
            None if fills => None,
            None => return Err(table.names.require(name).unwrap_err()),
        });
    }
    let kinds = places
        .iter()
        .map(|at| at.map_or(Kind::ANY, |at| table.kinds[at].clone()))
        .collect();
    let rows = table
        .rows
        .iter()
        .map(|row| {
            places
                .iter()
                .map(|at| at.map_or(Ok(Value::Null), |at| row[at].clone()))
                .collect()
        })
        .collect();
    Ok(Table::typed(Names::new(names.to_vec())?, kinds, rows))
}

pub(crate) fn element(target: &Value, index: &Value, is_optional: bool) -> Cell {
    let missing = || {
        if is_optional {
            Ok(Value::Null)
        } else {
            Err(Fault::expression(
                "в списке или таблице нет такого элемента",
                "there weren't enough elements in the enumeration to complete the operation",
            ))
        }
    };
    match (target, index) {
        (Value::List(_) | Value::Table(_), Value::Number(number)) => {
            if *number < 0.0 || number.fract() != 0.0 {
                return Err(Fault::expression(
                    "номер элемента должен быть целым и не меньше нуля",
                    "the index must be a non-negative integer",
                ));
            }
            let at = *number as usize;
            match target {
                Value::List(items) => items.get(at).cloned().unwrap_or_else(missing),
                Value::Table(table) => match table.rows.get(at) {
                    Some(row) => Ok(table.record(row)),
                    None => missing(),
                },
                _ => missing(),
            }
        }
        (Value::Table(table), Value::Record(key)) => {
            let mut places = Vec::with_capacity(key.cells.len());
            for (name, cell) in key.fields() {
                places.push((table.names.require(name)?, cell.clone()?));
            }
            let mut found = None;
            for row in table.rows.iter() {
                let mut fits = true;
                for (at, value) in &places {
                    fits = fits && row[*at].clone()?.equals(value)?;
                }
                if fits {
                    if found.is_some() {
                        return Err(Fault::expression(
                            "ключу соответствует несколько строк",
                            "the key matched more than one row in the table",
                        ));
                    }
                    found = Some(table.record(row));
                }
            }
            match found {
                Some(row) => Ok(row),
                None if is_optional => Ok(Value::Null),
                None => Err(Fault::expression(
                    "ключу не соответствует ни одна строка таблицы",
                    "the key didn't match any rows in the table",
                )),
            }
        }
        (Value::Null, _) if is_optional => Ok(Value::Null),
        _ => Err(Fault::expression(
            format!(
                "обращение {{{}}} к типу {} невозможно",
                index.type_name(),
                target.type_name()
            ),
            format!(
                "we cannot apply an index of type {} to the type {}",
                index.type_name(),
                target.type_name()
            ),
        )),
    }
}
