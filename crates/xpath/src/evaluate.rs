//! Вычисление выражения.

use std::cell::Cell;

use ro_codecs::xml::XmlTree;

use crate::node::{self, Kind, Node};
use crate::parse::{Axis, Expr, Op, Start, Step, Test};
use crate::value::{Value, number_of};
use crate::{Selected, XPathError, functions};

/// Сколько узлов можно просмотреть за одно вычисление.
const MAX_STEPS: usize = 2_000_000;

type Output = Result<Value, XPathError>;

/// Узел, для которого считают выражение, и его место среди отобранных.
#[derive(Debug, Clone, Copy)]
pub struct Context {
    pub node: Node,
    pub position: usize,
    pub size: usize,
}

pub struct Evaluator<'a> {
    pub tree: &'a XmlTree,
    left: Cell<usize>,
}

pub fn run(tree: &XmlTree, expr: &Expr) -> Result<Selected, XPathError> {
    let evaluator = Evaluator {
        tree,
        left: Cell::new(MAX_STEPS),
    };
    let start = Context {
        node: Node::Document,
        position: 1,
        size: 1,
    };
    Ok(match evaluator.eval(expr, start)? {
        Value::Nodes(nodes) => {
            let texts = nodes.into_iter().map(|own| evaluator.text(own));
            Selected::Nodes(texts.collect::<Result<_, _>>()?)
        }
        Value::Text(text) => Selected::Text(text),
        Value::Number(number) => Selected::Number(number),
        Value::Bool(flag) => Selected::Bool(flag),
    })
}

impl Evaluator<'_> {
    /// Списывает шаги. Чтение текста стоит столько, сколько в нём байтов.
    fn spend(&self, steps: usize) -> Result<(), XPathError> {
        let left = self.left.get().checked_sub(steps);
        self.left.set(left.ok_or(XPathError::TooLong)?);
        Ok(())
    }

    pub fn text(&self, own: Node) -> Result<String, XPathError> {
        let text = node::text(self.tree, own);
        self.spend(1 + text.len() / 16)?;
        Ok(text)
    }

    pub fn eval(&self, expr: &Expr, context: Context) -> Output {
        self.spend(1)?;
        Ok(match expr {
            Expr::Number(number) => Value::Number(*number),
            Expr::Text(text) => Value::Text(text.clone()),
            Expr::Negate(inner) => Value::Number(-self.eval(inner, context)?.number(self.tree)),
            Expr::Binary(op, left, right) => self.binary(*op, left, right, context)?,
            Expr::Call(name, arguments) => {
                let values = arguments.iter().map(|own| self.eval(own, context));
                let values = values.collect::<Result<_, _>>()?;
                functions::call(self, name, values, context)?
            }
            Expr::Path(start, steps) => {
                let mut nodes = match start {
                    Start::Context => vec![context.node],
                    Start::Root => vec![Node::Document],
                    Start::Value(inner, filters) => {
                        let nodes = self.eval(inner, context)?.nodes()?;
                        self.filter(nodes, filters)?
                    }
                };
                for step in steps {
                    nodes = self.step(&nodes, step)?;
                }
                Value::Nodes(nodes)
            }
        })
    }

    fn step(&self, from: &[Node], step: &Step) -> Result<Vec<Node>, XPathError> {
        let space = match &step.test {
            Test::Any(Some(prefix)) | Test::Name(Some(prefix), _) => Some(self.space(prefix)?),
            _ => None,
        };
        let mut output = Vec::new();
        for own in from {
            let mut found = node::along(self.tree, step.axis, *own);
            self.spend(1 + found.len())?;
            found.retain(|other| self.fits(*other, step, space));
            output.append(&mut self.filter(found, &step.filters)?);
        }
        if from.len() > 1 || step.axis.is_reverse() {
            output.sort_unstable();
            output.dedup();
        }
        Ok(output)
    }

    /// Пространство имён префикса ищется среди объявлений документа.
    fn space(&self, prefix: &str) -> Result<&str, XPathError> {
        if prefix == "xml" {
            return Ok("http://www.w3.org/XML/1998/namespace");
        }
        let root = self.tree.root();
        let nodes = std::iter::once(root).chain(self.tree.descendants(root));
        nodes
            .flat_map(|own| self.tree.declared(own))
            .find(|(known, _)| *known == prefix)
            .map(|(_, uri)| uri)
            .ok_or(XPathError::Unknown)
    }

    fn fits(&self, own: Node, step: &Step, space: Option<&str>) -> bool {
        let kind = node::kind(self.tree, own);
        let principal = match step.axis {
            Axis::Attribute => Kind::Attribute,
            _ => Kind::Element,
        };
        match &step.test {
            Test::Node => true,
            Test::Text => kind == Kind::Text,
            Test::Comment => kind == Kind::Comment,
            Test::Instruction(None) => kind == Kind::Instruction,
            Test::Instruction(Some(target)) => {
                kind == Kind::Instruction && node::name(self.tree, own).1 == *target
            }
            Test::Any(None) => kind == principal,
            Test::Any(Some(_)) => {
                kind == principal && Some(node::name(self.tree, own).0.as_str()) == space
            }
            Test::Name(_, wanted) => {
                let is_same = |(uri, local, _): (String, String, String)| {
                    local == *wanted && uri == space.unwrap_or_default()
                };
                kind == principal && is_same(node::name(self.tree, own))
            }
        }
    }

    fn filter(&self, mut nodes: Vec<Node>, filters: &[Expr]) -> Result<Vec<Node>, XPathError> {
        for filter in filters {
            let size = nodes.len();
            let mut kept = Vec::new();
            for (index, own) in nodes.into_iter().enumerate() {
                let context = Context {
                    node: own,
                    position: index + 1,
                    size,
                };
                let is_kept = match self.eval(filter, context)? {
                    Value::Number(number) => number == context.position as f64,
                    other => other.is_true(),
                };
                if is_kept {
                    kept.push(own);
                }
            }
            nodes = kept;
        }
        Ok(nodes)
    }

    fn binary(&self, op: Op, left: &Expr, right: &Expr, context: Context) -> Output {
        let a = self.eval(left, context)?;
        // Вторая часть логического выражения считается только при нужде.
        if matches!(op, Op::And | Op::Or) && a.is_true() == (op == Op::Or) {
            return Ok(Value::Bool(op == Op::Or));
        }
        let b = self.eval(right, context)?;
        let arithmetic =
            |act: fn(f64, f64) -> f64| Value::Number(act(a.number(self.tree), b.number(self.tree)));
        Ok(match op {
            Op::And | Op::Or => Value::Bool(b.is_true()),
            Op::Add => arithmetic(|a, b| a + b),
            Op::Subtract => arithmetic(|a, b| a - b),
            Op::Multiply => arithmetic(|a, b| a * b),
            Op::Divide => arithmetic(|a, b| a / b),
            Op::Remainder => arithmetic(|a, b| a % b),
            Op::Union => {
                let mut nodes = a.nodes()?;
                nodes.append(&mut b.nodes()?);
                nodes.sort_unstable();
                nodes.dedup();
                Value::Nodes(nodes)
            }
            _ => Value::Bool(self.compare(op, &a, &b)?),
        })
    }

    /// Набор узлов подходит, если подходит хотя бы один его узел.
    fn compare(&self, op: Op, a: &Value, b: &Value) -> Result<bool, XPathError> {
        let is_equality = matches!(op, Op::Equal | Op::NotEqual);
        let numbers = |a: f64, b: f64| match op {
            Op::Equal => a == b,
            Op::NotEqual => a != b,
            Op::Less => a < b,
            Op::LessEqual => a <= b,
            Op::Greater => a > b,
            _ => a >= b,
        };
        let texts = |a: &str, b: &str| match is_equality {
            true => (a == b) == (op == Op::Equal),
            false => numbers(number_of(a), number_of(b)),
        };
        let all = |nodes: &[Node]| -> Result<Vec<String>, XPathError> {
            nodes.iter().map(|own| self.text(*own)).collect()
        };
        let one = |text: &str, other: &Value, is_left: bool| {
            let order = |a: f64, b: f64| match is_left {
                true => numbers(a, b),
                false => numbers(b, a),
            };
            match other {
                Value::Number(number) => order(number_of(text), *number),
                Value::Text(other) if is_left => texts(text, other),
                Value::Text(other) => texts(other, text),
                _ => false,
            }
        };
        Ok(match (a, b) {
            (Value::Bool(_), _) | (_, Value::Bool(_)) => numbers(
                f64::from(u8::from(a.is_true())),
                f64::from(u8::from(b.is_true())),
            ),
            (Value::Nodes(a), Value::Nodes(b)) => {
                let (a, b) = (all(a)?, all(b)?);
                self.spend(a.len().saturating_mul(b.len()))?;
                a.iter().any(|a| b.iter().any(|b| texts(a, b)))
            }
            (Value::Nodes(nodes), other) => all(nodes)?.iter().any(|text| one(text, other, true)),
            (other, Value::Nodes(nodes)) => all(nodes)?.iter().any(|text| one(text, other, false)),
            (Value::Text(a), Value::Text(b)) => texts(a, b),
            _ => numbers(a.number(self.tree), b.number(self.tree)),
        })
    }
}
