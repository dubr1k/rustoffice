//! Линейная регрессия: LINEST и LINESTX. Считает функция листа.

use ro_calc::{Array, Value, worksheet_function};

use super::{ANY, Arguments, Function, table};
use crate::eval::{Eval, Line, Node, Out, Rel, header};
use crate::fault::Fault;
use crate::scalar::Scalar;

pub(super) static TABLE: &[Function] = &[
    table("LINEST", 2, ANY, |eval, a| {
        // Столбцы одной таблицы читаются по её видимым строкам.
        let place = a.place(0)?;
        let rel = eval.visible_table(place.0, false);
        fitted(eval, &rel, a)
    }),
    table("LINESTX", 3, ANY, |eval, a| {
        let rel = a.table(0, eval)?;
        fitted(eval, &rel, &a[1..])
    }),
];

fn refused() -> Fault {
    Fault::new(
        "LINEST: для регрессии не хватает строк с числами",
        "LINEST: there are not enough rows with numbers for a regression",
    )
}

/// Аргументы: значение, факторы и признак свободного члена.
fn fitted(eval: &mut Eval<'_>, rel: &Rel, a: &[Option<Node>]) -> Out {
    let (known, rest) = (a.need(0)?, a.len() - 1);
    // Последний аргумент — признак, если это логическое значение.
    let has_flag = rest > 1 && matches!(a.node(rest), Some(Node::Value(Scalar::Logical(_))));
    let has_constant = !has_flag || a.value(rest, eval)?.logical()?;
    let count = rest - usize::from(has_flag);
    let (mut answers, mut factors) = (Vec::new(), Vec::new());
    eval.each(rel, |eval, _| {
        let mut line = Vec::with_capacity(count + 1);
        line.extend(eval.value(known)?.number()?);
        for at in 1..=count {
            line.extend(a.number(at, eval)?);
        }
        // Строка с пустым значением в расчёт не входит.
        if line.len() == count + 1 {
            answers.push(Value::Number(line[0]));
            factors.extend(line[1..].iter().map(|own| Value::Number(*own)));
        }
        Ok(())
    })?;
    if answers.is_empty() {
        return Err(refused());
    }
    let rows = answers.len();
    let found = worksheet_function(
        "LINEST",
        vec![
            Value::array(Array::column(answers)),
            Value::array(Array::new(rows, count, factors)),
            Value::Bool(has_constant),
            Value::Bool(true),
        ],
    );
    let Value::Array(found) = found else {
        return Err(refused());
    };
    let cell = |row: usize, column: usize| match found.get(row, column) {
        Value::Number(number) => Scalar::Number(*number),
        _ => Scalar::Blank,
    };
    // На листе наклоны идут от последнего фактора к первому.
    let mut columns = Vec::new();
    let mut line = Vec::new();
    for (row, slope, constant) in [
        (0, "Slope", "Intercept"),
        (1, "StandardErrorSlope", "StandardErrorIntercept"),
    ] {
        for at in 1..=count {
            columns.push(header(&format!("{slope}{at}")));
            line.push(cell(row, count - at));
        }
        columns.push(header(constant));
        line.push(cell(row, count));
    }
    for (name, row, column) in [
        ("CoefficientOfDetermination", 2, 0),
        ("StandardError", 2, 1),
        ("FStatistic", 3, 0),
        ("DegreesOfFreedom", 3, 1),
        ("RegressionSumOfSquares", 4, 0),
        ("ResidualSumOfSquares", 4, 1),
    ] {
        columns.push(header(name));
        line.push(cell(row, column));
    }
    let line: Line = line.into();
    Ok(Rel::new(columns, vec![line]).into())
}
