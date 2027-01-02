//! Функции контекста фильтра.

use std::rc::Rc;

use super::{ANY, Arguments, Function, blank, logical, plain, table};
use crate::context::Filter;
use crate::dataset::{NONE, Place};
use crate::eval::{Current, Eval, Lines, Node, Out, Rel, Val, combinations_in};
use crate::fault::Fault;

pub(super) static TABLE: &[Function] = &[
    table("ALL", 0, ANY, |eval, a| all(eval, a, true)),
    table("ALLCROSSFILTERED", 1, 1, |eval, a| all(eval, a, true)),
    table("ALLEXCEPT", 2, ANY, |eval, a| {
        let Some(Node::Table(own)) = a.node(0) else {
            return Err(needs_table());
        };
        let mut places = eval.all_except(a)?;
        places.retain(|place| place.0 == *own);
        Ok(eval.combinations(&places, true).into())
    }),
    table("ALLNOBLANKROW", 1, ANY, |eval, a| all(eval, a, false)),
    table("ALLSELECTED", 0, ANY, |eval, a| {
        let context = eval.selected.clone();
        eval.within(context, |eval| match a.node(0) {
            Some(Node::Table(own)) => Ok(eval.visible_table(*own, true).into()),
            Some(_) => {
                let places = eval.places(a)?;
                let context = eval.context.clone();
                Ok(combinations_in(eval, &context, &places, true).into())
            }
            None => Err(needs_table()),
        })
    }),
    plain("CALCULATE", 1, ANY, |eval, a| {
        eval.calculate(a.need(0)?, &a[1..])
    }),
    table("CALCULATETABLE", 1, ANY, |eval, a| {
        eval.calculate(a.need(0)?, &a[1..])
    }),
    table("CROSSFILTER", 3, 3, |_, _| Err(only_in_calculate())),
    table("DISTINCT", 1, 1, |eval, a| values(eval, a, false)),
    plain("EARLIER", 1, 2, |eval, a| {
        let skip = a.number_or(1, eval, 1.0)? as usize;
        outer(eval, a, skip)
    }),
    plain("EARLIEST", 1, 1, |eval, a| {
        // Самая внешняя строка, в которой столбец известен.
        let mut last = outer(eval, a, 0)?;
        let mut skip = 1;
        while let Ok(value) = outer(eval, a, skip) {
            last = value;
            skip += 1;
        }
        Ok(last)
    }),
    table("FILTER", 2, 2, |eval, a| {
        let rel = a.table(0, eval)?;
        let test = a.need(1)?;
        let mut kept = Vec::new();
        eval.each(&rel, |eval, at| {
            if eval.value(test)?.logical()? {
                kept.push(at);
            }
            Ok(())
        })?;
        Ok(rel.pick(&kept).into())
    }),
    table("FILTERS", 1, 1, |eval, a| {
        // Только отборы самого столбца, без влияния остальных.
        let place = a.place(0)?;
        let own = eval.context.filters.iter();
        let own = own.filter(|own| covers(eval, own, place)).cloned();
        let context = eval.context.with(own.collect());
        Ok(combinations_in(eval, &context, &[place], true).into())
    }),
    plain("HASONEFILTER", 1, 1, |eval, a| {
        let place = a.place(0)?;
        let is_single = eval.context.filters.iter().any(|own| match own {
            Filter::Values { column, codes } => *column == place && codes.iter().count() == 1,
            Filter::Rows { rows, removed, .. } => {
                covers(eval, own, place) && !removed.contains(&place) && rows.len() == 1
            }
            Filter::Tuples { .. } => false,
        });
        logical(is_single)
    }),
    plain("HASONEVALUE", 1, 1, |eval, a| {
        let place = a.place(0)?;
        logical(eval.context.values(eval.data, place, true).len() == 1)
    }),
    plain("ISCROSSFILTERED", 1, 1, |eval, a| {
        let places = eval.places(a)?;
        let tables: Vec<usize> = places.iter().map(|own| own.0).collect();
        let found = eval.context.filters.iter().any(|own| {
            let routes = &eval.context.routes;
            let sources: Vec<usize> = match own {
                Filter::Values { column, .. } => vec![column.0],
                Filter::Tuples { columns, .. } => columns.iter().map(|own| own.0).collect(),
                Filter::Rows { table, .. } => routes.expanded(*table).collect(),
            };
            sources.iter().any(|own| {
                tables
                    .iter()
                    .any(|table| routes.path(*table, *own).is_some())
            })
        });
        logical(found)
    }),
    plain("ISFILTERED", 1, 1, |eval, a| {
        let places = eval.places(a)?;
        let found = eval
            .context
            .filters
            .iter()
            .any(|own| places.iter().any(|place| covers(eval, own, *place)));
        logical(found)
    }),
    plain("ISINSCOPE", 1, 1, |eval, a| {
        logical(eval.scope.contains(&a.place(0)?))
    }),
    table("KEEPFILTERS", 1, 1, |eval, a| eval.eval(a.need(0)?)),
    plain("LOOKUPVALUE", 3, ANY, |eval, a| {
        let result = a.place(0)?;
        let mut wanted = Vec::new();
        let mut at = 1;
        while at + 1 < a.len() {
            wanted.push((a.place(at)?, a.value(at + 1, eval)?));
            at += 2;
        }
        let other = if at < a.len() { a.node(at) } else { None };
        let rows = (0..eval.data.tables[result.0].rows as u32).filter(|row| {
            wanted.iter().all(|(place, value)| {
                let code = eval.context.code(eval.data, result.0, *row, *place);
                eval.data.column(*place).values[code as usize].identical(value)
            })
        });
        let column = eval.data.column(result);
        let mut codes: Vec<u32> = rows.map(|row| column.codes[row as usize]).collect();
        codes.sort_unstable();
        codes.dedup();
        match (codes[..].first(), codes.len(), other) {
            (Some(code), 1, _) => Ok(column.values[*code as usize].clone().into()),
            (_, _, Some(other)) => eval.eval(other),
            (None, ..) => blank(),
            _ => Err(Fault::new(
                "LOOKUPVALUE: найдено несколько разных значений",
                "a table of multiple values was supplied where a single value was expected",
            )),
        }
    }),
    plain("RELATED", 1, 1, |eval, a| {
        let place = a.place(0)?;
        let found = eval.rows.iter().rev().find_map(|own| match own {
            Current::Base { table, row } if *row != NONE => {
                eval.context.routes.follow(eval.data, *table, *row, place.0)
            }
            _ => None,
        });
        match found {
            Some(row) => Ok(eval.data.column(place).value(row).clone().into()),
            None => Err(Fault::new(
                "RELATED: нет строки таблицы, связанной с этим столбцом",
                "the column has no relationship to any table available in the current context",
            )),
        }
    }),
    table("RELATEDTABLE", 1, 1, |eval, a| {
        eval.calculate(a.need(0)?, &[])
    }),
    table("REMOVEFILTERS", 0, ANY, |_, _| Err(only_in_calculate())),
    plain("SELECTEDVALUE", 1, 2, |eval, a| {
        let place = a.place(0)?;
        let codes = eval.context.values(eval.data, place, true);
        match codes[..] {
            [code] => Ok(eval.data.column(place).values[code as usize].clone().into()),
            _ => Ok(a.value(1, eval)?.into()),
        }
    }),
    table("TREATAS", 2, ANY, |eval, a| {
        let rel = a.table(0, eval)?;
        let places = eval.places(&a[1..])?;
        if rel.columns.len() != places.len() {
            return Err(crate::eval::wrong_width(rel.columns.len(), places.len()));
        }
        let columns = places
            .iter()
            .map(|place| crate::eval::Header {
                table: Some(eval.data.tables[place.0].name.clone()),
                name: eval.data.column(*place).name.clone(),
                place: Some(*place),
            })
            .collect();
        // Значения, которых нет в столбце модели, отбрасываются.
        let mut lines = rel.all_lines(eval.data);
        lines.retain(|line| {
            line.iter()
                .zip(&places)
                .all(|(value, place)| eval.data.column(*place).code(value).is_some())
        });
        Ok(Rel::new(columns, lines).into())
    }),
    table("USERELATIONSHIP", 2, 2, |_, _| Err(only_in_calculate())),
    table("VALUES", 1, 1, |eval, a| values(eval, a, true)),
];

fn needs_table() -> Fault {
    Fault::new("нужна таблица модели", "a table of the model is required")
}

fn only_in_calculate() -> Fault {
    Fault::new(
        "эта функция допустима только среди условий CALCULATE",
        "this function can only be used as a filter argument of CALCULATE",
    )
}

/// Отбор затрагивает столбец напрямую.
fn covers(eval: &Eval<'_>, filter: &Filter, place: Place) -> bool {
    match filter {
        Filter::Values { column, .. } => *column == place,
        Filter::Tuples { columns, .. } => columns.contains(&place),
        Filter::Rows { table, removed, .. } => {
            eval.context
                .routes
                .expanded(*table)
                .any(|own| own == place.0)
                && !removed.contains(&place)
        }
    }
}

fn outer(eval: &mut Eval<'_>, a: &[Option<Node>], skip: usize) -> Out {
    match a.need(0)? {
        Node::Column { place, table, name } => {
            Ok(eval.column(*place, table.as_deref(), name, skip)?.into())
        }
        _ => Err(Fault::new(
            "нужен столбец",
            "a column reference is required",
        )),
    }
}

/// Таблица или столбцы без учёта отборов.
fn all(eval: &mut Eval<'_>, a: &[Option<Node>], with_blank: bool) -> Out {
    let context = Rc::new(eval.context.with(Vec::new()));
    match a.node(0) {
        Some(Node::Table(own)) => {
            let own = *own;
            eval.within(context, |eval| {
                Ok(eval.visible_table(own, with_blank).into())
            })
        }
        Some(Node::Column { .. }) => {
            let places = eval.places(a)?;
            let first = places[0].0;
            if places.iter().any(|own| own.0 != first) {
                return Err(Fault::new(
                    "столбцы ALL должны быть из одной таблицы",
                    "all column arguments of ALL must be from the same table",
                ));
            }
            Ok(eval.combinations(&places, with_blank).into())
        }
        _ => Err(needs_table()),
    }
}

fn values(eval: &mut Eval<'_>, a: &[Option<Node>], with_blank: bool) -> Out {
    match a.need(0)? {
        Node::Table(own) => {
            let rel = eval.visible_table(*own, with_blank);
            if with_blank {
                return Ok(rel.into());
            }
            Ok(unique(eval, &rel).into())
        }
        Node::Column {
            place: Some(place), ..
        } => {
            let context = eval.context.clone();
            Ok(combinations_in(eval, &context, &[*place], with_blank).into())
        }
        node => match eval.eval(node)? {
            Val::Table(rel) => Ok(unique(eval, &rel).into()),
            Val::Scalar(_) => Err(needs_table()),
        },
    }
}

/// Строки без повторов.
pub(super) fn unique(eval: &Eval<'_>, rel: &Rel) -> Rel {
    let mut seen = std::collections::HashSet::new();
    let mut kept = Vec::new();
    for at in 0..rel.len() {
        if seen.insert(crate::eval::line_key(&rel.line(eval.data, at))) {
            kept.push(at);
        }
    }
    if kept.len() == rel.len() && matches!(rel.lines, Lines::Base { .. }) {
        return rel.clone();
    }
    rel.pick(&kept)
}
