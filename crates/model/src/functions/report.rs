//! Таблицы текстом, строки меры и сводка по столбцам модели.

use super::{Arguments, Function, plain, table};
use crate::eval::{Eval, Header, Line, Node, Rel, header};
use crate::fault::Fault;
use crate::scalar::Scalar;

/// Столько строк TOCSV и TOJSON выводят, если предел не задан.
const SHOWN: f64 = 10.0;

pub(super) static TABLE: &[Function] = &[
    table("COLUMNSTATISTICS", 0, 0, |eval, _| {
        let names = [
            "Table Name",
            "Column Name",
            "Min",
            "Max",
            "Cardinality",
            "Max Length",
        ];
        let mut lines: Vec<Line> = Vec::new();
        for own in &eval.data.tables {
            for column in &own.columns {
                let values = column.values.iter().filter(|own| !own.is_blank());
                let edge = |is_last: bool| {
                    let found = values.clone().reduce(|best, own| {
                        let order = own.rank(best);
                        let wins = if is_last {
                            order.is_gt()
                        } else {
                            order.is_lt()
                        };
                        if wins { own } else { best }
                    });
                    found.cloned().unwrap_or(Scalar::Blank)
                };
                let texts = values.clone().filter_map(|own| match own {
                    Scalar::Text(text) => Some(text.chars().count()),
                    _ => None,
                });
                let used: std::collections::HashSet<u32> = column.codes.iter().copied().collect();
                lines.push(
                    [
                        Scalar::text(&*own.name),
                        Scalar::text(&*column.name),
                        edge(false),
                        edge(true),
                        Scalar::Number(used.len() as f64),
                        texts
                            .max()
                            .map_or(Scalar::Blank, |own| Scalar::Number(own as f64)),
                    ]
                    .into(),
                );
            }
        }
        Ok(Rel::new(names.map(header).to_vec(), lines).into())
    }),
    table("DETAILROWS", 1, 1, |eval, a| {
        // Своего выражения для строк у мер Power Pivot нет: показываются строки
        // таблицы, где лежит мера.
        let home = match a.node(0) {
            Some(Node::Measure(at)) => eval.data.measures.get(*at),
            _ => None,
        };
        let home = home.and_then(|own| eval.data.find(&own.table));
        let home = home
            .ok_or_else(|| Fault::new("нужна мера модели", "a measure of the model is required"))?;
        Ok(eval.visible_table(home, false).into())
    }),
    plain("TOCSV", 1, 4, |eval, a| {
        let (rel, count) = shown(eval, a)?;
        let sign = match a.node(2) {
            Some(_) => a.name(2, eval)?,
            None => ",".to_owned(),
        };
        let has_header = a.node(3).is_none() || a.value(3, eval)?.logical()?;
        let quoted = |text: String| {
            let is_special = text.contains(&sign) || text.contains(['"', '\n', '\r']);
            match is_special {
                true => format!("\"{}\"", text.replace('"', "\"\"")),
                false => text,
            }
        };
        let mut lines: Vec<String> = Vec::with_capacity(count + 1);
        if has_header {
            let names = rel.columns.iter().map(|own| quoted(full_name(own)));
            lines.push(names.collect::<Vec<_>>().join(&sign));
        }
        for at in 0..count {
            let line = rel.line(eval.data, at);
            let cells = line.iter().map(|own| quoted(own.string().to_string()));
            lines.push(cells.collect::<Vec<_>>().join(&sign));
        }
        Ok(Scalar::text(lines.join("\n")).into())
    }),
    plain("TOJSON", 1, 2, |eval, a| {
        let (rel, count) = shown(eval, a)?;
        let names: Vec<String> = rel
            .columns
            .iter()
            .map(|own| json_text(&full_name(own)))
            .collect();
        let rows = (0..count).map(|at| {
            let line = rel.line(eval.data, at);
            let cells = line.iter().map(|own| match own {
                Scalar::Blank => "null".to_owned(),
                Scalar::Number(number) if !number.is_finite() => "null".to_owned(),
                Scalar::Number(_) | Scalar::Logical(_) => own.string().to_lowercase(),
                other => json_text(&other.string()),
            });
            format!("[{}]", cells.collect::<Vec<_>>().join(","))
        });
        let text = format!(
            "{{\"header\":[{}],\"rowCount\":{},\"data\":[{}]}}",
            names.join(","),
            rel.len(),
            rows.collect::<Vec<_>>().join(",")
        );
        Ok(Scalar::text(text).into())
    }),
];

/// Таблица и сколько её строк показать.
fn shown(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Result<(std::rc::Rc<Rel>, usize), Fault> {
    let rel = a.table(0, eval)?;
    let most = a.number_or(1, eval, SHOWN)?;
    // Отрицательный предел снимает ограничение.
    let count = match most < 0.0 {
        true => rel.len(),
        false => rel.len().min(most as usize),
    };
    eval.spend(count * rel.columns.len())?;
    Ok((rel, count))
}

fn full_name(own: &Header) -> String {
    let name = own.name.replace(']', "]]");
    match &own.table {
        Some(table) => format!("'{}'[{name}]", table.replace('\'', "''")),
        None => format!("[{name}]"),
    }
}

fn json_text(text: &str) -> String {
    let mut output = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            own if own.is_control() => output.push_str(&format!("\\u{:04x}", u32::from(own))),
            own => output.push(own),
        }
    }
    output.push('"');
    output
}
