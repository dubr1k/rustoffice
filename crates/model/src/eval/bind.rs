//! Сопоставляет имена формулы с моделью до вычисления.

use std::sync::Arc;

use super::unknown_name;
use crate::dataset::{Dataset, Place, unknown_column, unknown_table};
use crate::definition::same;
use crate::fault::Fault;
use crate::functions::{self, Function};
use crate::scalar::Scalar;
use crate::syntax::{Expr, Operator};

#[derive(Debug)]
pub(crate) enum Node {
    Value(Scalar),
    /// Без `place` столбец ищется по имени в строке перебора.
    Column {
        place: Option<Place>,
        table: Option<Arc<str>>,
        name: Arc<str>,
    },
    Measure(usize),
    Table(usize),
    Variable(Arc<str>),
    /// Ключевое слово функции: `DESC`, `MONTH`, `DENSE`.
    Word(Arc<str>),
    Call(&'static Function, Vec<Option<Node>>),
    Negative(Box<Node>),
    Not(Box<Node>),
    Binary(Operator, Box<Node>, Box<Node>),
    In(Box<Node>, Box<Node>),
    Tuple(Vec<Node>),
    Rows(Vec<Node>),
    Variables(Vec<(Arc<str>, Node)>, Box<Node>),
}

impl Node {
    /// Выражение заведомо возвращает таблицу.
    pub fn is_table(&self) -> bool {
        match self {
            Self::Table(_) | Self::Rows(_) => true,
            Self::Call(function, _) => function.is_table,
            Self::Variables(_, body) => body.is_table(),
            _ => false,
        }
    }

    pub fn place(&self) -> Option<Place> {
        match self {
            Self::Column { place, .. } => *place,
            _ => None,
        }
    }

    pub fn word(&self) -> Option<&str> {
        match self {
            Self::Word(name) => Some(name),
            _ => None,
        }
    }

    /// Столбцы, к которым выражение обращается напрямую.
    pub fn columns(&self, output: &mut Vec<Place>) {
        let mut all = |nodes: &[&Node]| {
            for node in nodes {
                node.columns(output);
            }
        };
        match self {
            Self::Column {
                place: Some(place), ..
            } => {
                if !output.contains(place) {
                    output.push(*place);
                }
            }
            // Итог внутри условия считает свои столбцы сам.
            Self::Call(function, arguments) if function.reads_columns(arguments.len()) => {}
            Self::Call(_, arguments) => {
                for node in arguments.iter().flatten() {
                    node.columns(output);
                }
            }
            Self::Negative(inner) | Self::Not(inner) => all(&[inner]),
            Self::Binary(_, left, right) | Self::In(left, right) => all(&[left, right]),
            Self::Tuple(items) | Self::Rows(items) => all(&items.iter().collect::<Vec<_>>()),
            Self::Variables(variables, body) => {
                for (_, node) in variables {
                    node.columns(output);
                }
                body.columns(output);
            }
            _ => {}
        }
    }
}

pub(super) fn bind(data: &Dataset, extra: &[(Arc<str>, Expr)], expr: &Expr) -> Result<Node, Fault> {
    bind_with(data, extra, expr, &[])
}

/// Формула меры таблицы `home`: `SUM([Сумма])` берёт столбец этой таблицы.
pub(super) fn bind_measure(
    data: &Dataset,
    extra: &[(Arc<str>, Expr)],
    expr: &Expr,
    home: Option<usize>,
) -> Result<Node, Fault> {
    Binder {
        data,
        extra,
        variables: Vec::new(),
        home,
    }
    .node(expr)
}

pub(super) fn bind_with(
    data: &Dataset,
    extra: &[(Arc<str>, Expr)],
    expr: &Expr,
    variables: &[Arc<str>],
) -> Result<Node, Fault> {
    Binder {
        data,
        extra,
        variables: variables.to_vec(),
        home: None,
    }
    .node(expr)
}

struct Binder<'a> {
    data: &'a Dataset,
    extra: &'a [(Arc<str>, Expr)],
    variables: Vec<Arc<str>>,
    home: Option<usize>,
}

impl Binder<'_> {
    fn measure(&self, name: &str) -> Option<usize> {
        let extra = self.extra.iter().position(|(own, _)| same(own, name));
        extra
            .map(|at| at + self.data.measures.len())
            .or_else(|| self.data.measure(name))
    }

    fn node(&mut self, expr: &Expr) -> Result<Node, Fault> {
        Ok(match expr {
            Expr::Number(number) => Node::Value(Scalar::Number(*number)),
            Expr::Text(text) => Node::Value(Scalar::Text(text.clone())),
            Expr::Column(table, name) => self.column(table.as_ref(), name)?,
            Expr::Table(name) => {
                Node::Table(self.data.find(name).ok_or_else(|| unknown_table(name))?)
            }
            Expr::Name(name) => self.name(name),
            Expr::Call(name, arguments) => {
                let function = functions::find(name).ok_or_else(|| {
                    Fault::new(
                        format!("функция {name} не поддерживается"),
                        format!("the function {name} is not supported"),
                    )
                })?;
                if !(function.least..=function.most).contains(&arguments.len()) {
                    return Err(Fault::new(
                        format!(
                            "у функции {name} неверное число аргументов: {}",
                            arguments.len()
                        ),
                        format!(
                            "{} arguments passed to {name}, which is wrong",
                            arguments.len()
                        ),
                    ));
                }
                let mut arguments: Vec<Option<Node>> = arguments
                    .iter()
                    .map(|own| own.as_ref().map(|own| self.node(own)).transpose())
                    .collect::<Result<_, _>>()?;
                if let [Some(own)] = &mut arguments[..]
                    && function.totals_column()
                {
                    self.settle(own);
                }
                Node::Call(function, arguments)
            }
            Expr::Negative(inner) => Node::Negative(self.node(inner)?.into()),
            Expr::Not(inner) => Node::Not(self.node(inner)?.into()),
            Expr::Binary(operator, left, right) => {
                Node::Binary(*operator, self.node(left)?.into(), self.node(right)?.into())
            }
            Expr::In(left, right) => Node::In(self.node(left)?.into(), self.node(right)?.into()),
            Expr::Tuple(items) => Node::Tuple(self.nodes(items)?),
            Expr::Rows(items) => Node::Rows(self.nodes(items)?),
            Expr::Variables(variables, body) => {
                let start = self.variables.len();
                let mut output = Vec::with_capacity(variables.len());
                for (name, expr) in variables {
                    output.push((name.clone(), self.node(expr)?));
                    self.variables.push(name.clone());
                }
                let body = self.node(body)?;
                self.variables.truncate(start);
                Node::Variables(output, body.into())
            }
        })
    }

    /// Столбец без таблицы внутри итога ищется в таблице меры.
    fn settle(&self, node: &mut Node) {
        if let Node::Column { place, table, name } = node
            && place.is_none()
            && let Some(home) = self.home
            && let Some(at) = self.data.tables[home].column(name)
        {
            *place = Some((home, at));
            *table = Some(self.data.tables[home].name.clone());
        }
    }

    fn nodes(&mut self, items: &[Expr]) -> Result<Vec<Node>, Fault> {
        items.iter().map(|item| self.node(item)).collect()
    }

    /// Имя без таблицы сначала ищется среди мер, с таблицей — среди столбцов.
    fn column(&self, table: Option<&Arc<str>>, name: &Arc<str>) -> Result<Node, Fault> {
        let free = |place| Node::Column {
            place,
            table: table.cloned(),
            name: name.clone(),
        };
        let Some(own) = table else {
            return Ok(self.measure(name).map_or_else(|| free(None), Node::Measure));
        };
        // Столбец переменной: `Таблица` может быть именем VAR.
        if self.variables.iter().any(|variable| same(variable, own)) {
            return Ok(Node::Column {
                place: None,
                table: None,
                name: name.clone(),
            });
        }
        let at = self.data.find(own).ok_or_else(|| unknown_table(own))?;
        if let Some(column) = self.data.tables[at].column(name) {
            return Ok(free(Some((at, column))));
        }
        self.measure(name)
            .map(Node::Measure)
            .ok_or_else(|| unknown_column(own, name))
    }

    fn name(&self, name: &Arc<str>) -> Node {
        let variable = self.variables.iter().rev().find(|own| same(own, name));
        if let Some(variable) = variable {
            return Node::Variable(variable.clone());
        }
        if let Some(table) = self.data.find(name) {
            return Node::Table(table);
        }
        match name.to_uppercase().as_str() {
            "TRUE" => Node::Value(Scalar::Logical(true)),
            "FALSE" => Node::Value(Scalar::Logical(false)),
            upper => Node::Word(upper.into()),
        }
    }
}

/// Проверяет ссылки формулы, не вычисляя её.
impl Dataset {
    pub fn check(&self, formula: &str) -> Result<(), Fault> {
        let expr = crate::syntax::expression(formula)?;
        let node = bind(self, &[], &expr)?;
        // Голое слово вне аргументов функции — опечатка в имени.
        match node {
            Node::Word(name) => Err(unknown_name(&name)),
            _ => Ok(()),
        }
    }
}
