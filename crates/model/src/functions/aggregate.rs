use ro_calc::numeric::{self, Sum, special};

use super::{Arguments, Function, blank, logical, number, plain};
use crate::context::Codes;
use crate::eval::{Eval, Node, Out};
use crate::fault::Fault;
use crate::scalar::Scalar;

/// Итог по набору значений. Пустые значения уже убраны.
type Total = fn(&[f64]) -> Option<f64>;

macro_rules! total {
    ($name:literal, $by_row:literal, $total:expr) => {
        [
            plain($name, 1, 1, |eval, a| {
                let total: Total = $total;
                let values = column_numbers(eval, a)?;
                Ok(total(&values).map_or(Scalar::Blank, Scalar::Number).into())
            }),
            plain($by_row, 2, 2, |eval, a| {
                let total: Total = $total;
                let values = row_numbers(eval, a)?;
                Ok(total(&values).map_or(Scalar::Blank, Scalar::Number).into())
            }),
        ]
    };
}

const SUM: [Function; 2] = total!("SUM", "SUMX", |own| {
    (!own.is_empty()).then(|| numeric::sum(own.iter().copied()))
});
const AVERAGE: [Function; 2] = total!("AVERAGE", "AVERAGEX", mean);
const PRODUCT: [Function; 2] = total!("PRODUCT", "PRODUCTX", |own| {
    (!own.is_empty()).then(|| own.iter().product())
});
const MEDIAN: [Function; 2] = total!("MEDIAN", "MEDIANX", |own| quantile(own, 0.5, false));
const GEOMEAN: [Function; 2] = total!("GEOMEAN", "GEOMEANX", |own| {
    (!own.is_empty()).then(|| {
        let logs = numeric::sum(own.iter().map(|own| own.ln()));
        (logs / own.len() as f64).exp()
    })
});
const STDEV_S: [Function; 2] = total!("STDEV.S", "STDEVX.S", |own| spread(own, 1, true));
const STDEV_P: [Function; 2] = total!("STDEV.P", "STDEVX.P", |own| spread(own, 0, true));
const VAR_S: [Function; 2] = total!("VAR.S", "VARX.S", |own| spread(own, 1, false));
const VAR_P: [Function; 2] = total!("VAR.P", "VARX.P", |own| spread(own, 0, false));

const fn joined<const N: usize>(groups: &[&[Function]]) -> [Function; N] {
    let mut output = [const { plain("", 0, 0, |_, _| blank()) }; N];
    let (mut group, mut at) = (0, 0);
    while group < groups.len() {
        let mut row = 0;
        while row < groups[group].len() {
            let own = &groups[group][row];
            output[at] = Function {
                name: own.name,
                least: own.least,
                most: own.most,
                is_table: own.is_table,
                call: own.call,
            };
            at += 1;
            row += 1;
        }
        group += 1;
    }
    output
}

static ALL: [Function; 18 + OTHER.len()] = joined(&[
    &SUM, &AVERAGE, &PRODUCT, &MEDIAN, &GEOMEAN, &STDEV_S, &STDEV_P, &VAR_S, &VAR_P, OTHER,
]);

pub(super) static TABLE: &[Function] = &ALL;

const OTHER: &[Function] = &[
    plain("APPROXIMATEDISTINCTCOUNT", 1, 1, |eval, a| {
        distinct(eval, a, true)
    }),
    plain("AVERAGEA", 1, 1, |eval, a| {
        let values: Result<Vec<f64>, Fault> = column_values(eval, a)?
            .iter()
            .filter(|own| !own.is_blank())
            .map(loose)
            .collect();
        Ok(mean(&values?).map_or(Scalar::Blank, Scalar::Number).into())
    }),
    plain("COUNT", 1, 1, |eval, a| {
        count(&column_values(eval, a)?, |own| {
            !own.is_blank() && !matches!(own, Scalar::Logical(_))
        })
    }),
    plain("COUNTA", 1, 1, |eval, a| {
        count(&column_values(eval, a)?, |own| !own.is_blank())
    }),
    plain("COUNTAX", 2, 2, |eval, a| {
        count(&row_values(eval, a)?, |own| !own.is_blank())
    }),
    plain("COUNTBLANK", 1, 1, |eval, a| {
        count(&column_values(eval, a)?, |own| {
            own.is_blank() || matches!(own, Scalar::Text(text) if text.is_empty())
        })
    }),
    plain("COUNTROWS", 1, 1, |eval, a| {
        let rows = a.table(0, eval)?.len();
        if rows == 0 {
            blank()
        } else {
            number(rows as f64)
        }
    }),
    plain("COUNTX", 2, 2, |eval, a| {
        count(&row_values(eval, a)?, |own| {
            !own.is_blank() && !matches!(own, Scalar::Logical(_))
        })
    }),
    plain("DISTINCTCOUNT", 1, 1, |eval, a| distinct(eval, a, true)),
    plain("DISTINCTCOUNTNOBLANK", 1, 1, |eval, a| {
        distinct(eval, a, false)
    }),
    plain("MAX", 1, 2, |eval, a| extreme(eval, a, true)),
    plain("MAXA", 1, 1, |eval, a| extreme(eval, a, true)),
    plain("MAXX", 2, 3, |eval, a| {
        let values = row_values(eval, a)?;
        Ok(best(values, true)?.into())
    }),
    plain("MIN", 1, 2, |eval, a| extreme(eval, a, false)),
    plain("MINA", 1, 1, |eval, a| extreme(eval, a, false)),
    plain("MINX", 2, 3, |eval, a| {
        let values = row_values(eval, a)?;
        Ok(best(values, false)?.into())
    }),
    plain("PERCENTILE.EXC", 2, 2, |eval, a| {
        let part = a.number_or(1, eval, 0.0)?;
        percentile(&column_numbers(eval, a)?, part, true)
    }),
    plain("PERCENTILE.INC", 2, 2, |eval, a| {
        let part = a.number_or(1, eval, 0.0)?;
        percentile(&column_numbers(eval, a)?, part, false)
    }),
    plain("PERCENTILEX.EXC", 3, 3, |eval, a| {
        let part = a.number_or(2, eval, 0.0)?;
        percentile(&row_numbers(eval, a)?, part, true)
    }),
    plain("PERCENTILEX.INC", 3, 3, |eval, a| {
        let part = a.number_or(2, eval, 0.0)?;
        percentile(&row_numbers(eval, a)?, part, false)
    }),
    plain("RANK.EQ", 2, 3, |eval, a| {
        let value = a.value(0, eval)?;
        let is_ascending = is_ascending(a, 2, eval)?;
        let mut rank = 1;
        for other in column_values(eval, &a[1..])? {
            let order = other.rank(&value);
            let is_ahead = if is_ascending {
                order.is_lt()
            } else {
                order.is_gt()
            };
            rank += i32::from(is_ahead && !other.is_blank());
        }
        number(f64::from(rank))
    }),
    plain("RANKX", 2, 5, rank),
    plain("CONCATENATEX", 2, ANY_ARGUMENTS, |eval, a| {
        let rel = a.table(0, eval)?;
        let separator = a.name(2, eval)?;
        let order = super::tables::sort_keys(eval, a, 3)?;
        let node = a.need(1)?;
        let places = super::tables::ordered(eval, &rel, &order)?;
        let mut parts = vec![String::new(); rel.len()];
        eval.each(&rel, |eval, at| {
            parts[at] = eval.value(node)?.string().to_string();
            Ok(())
        })?;
        let parts: Vec<_> = places.iter().map(|at| &*parts[*at]).collect();
        Ok(Scalar::text(parts.join(&separator)).into())
    }),
    plain("ISEMPTY", 1, 1, |eval, a| {
        logical(a.table(0, eval)?.len() == 0)
    }),
];

const ANY_ARGUMENTS: usize = super::ANY;

fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| numeric::sum(values.iter().copied()) / values.len() as f64)
}

fn spread(values: &[f64], less: usize, is_root: bool) -> Option<f64> {
    let count = values.len().checked_sub(less).filter(|own| *own > 0)?;
    let mean = mean(values)?;
    let total = numeric::sum(values.iter().map(|own| (own - mean).powi(2)));
    let spread = total / count as f64;
    Some(if is_root { spread.sqrt() } else { spread })
}

fn quantile(values: &[f64], part: f64, is_exclusive: bool) -> Option<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let count = sorted.len() as f64;
    let place = if is_exclusive {
        part * (count + 1.0) - 1.0
    } else {
        part * (count - 1.0)
    };
    if sorted.is_empty() || place < 0.0 || place > count - 1.0 {
        return None;
    }
    let low = place.floor();
    let (a, b) = (sorted[low as usize], sorted[place.ceil() as usize]);
    Some(a + (b - a) * (place - low))
}

fn percentile(values: &[f64], part: f64, is_exclusive: bool) -> Out {
    if values.is_empty() {
        return blank();
    }
    quantile(values, part, is_exclusive).map_or_else(
        || {
            Err(Fault::new(
                "доля выходит за допустимые границы",
                "the percentile value is out of range",
            ))
        },
        number,
    )
}

/// Значения столбца в видимых строках. Вместо столбца модели подойдёт столбец
/// таблицы в переменной.
fn column_values(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Result<Vec<Scalar>, Fault> {
    let place = a.place(0)?;
    let rows = eval.context.visible(eval.data, place.0);
    eval.spend(rows.len() / 64)?;
    let column = eval.data.column(place);
    Ok(rows.iter().map(|row| column.value(*row).clone()).collect())
}

fn text_total(name: &str) -> Fault {
    Fault::new(
        format!("в столбце {name} текст, числовой итог невозможен"),
        format!("the column {name} contains text and cannot be aggregated"),
    )
}

/// Числа столбца. Читаются прямо из словаря.
fn column_numbers(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Result<Vec<f64>, Fault> {
    let place = a.place(0)?;
    let rows = eval.context.visible(eval.data, place.0);
    eval.spend(rows.len() / 64)?;
    let column = eval.data.column(place);
    let numbers: Vec<Option<f64>> = column
        .values
        .iter()
        .map(|value| match value {
            Scalar::Number(number) | Scalar::Date(number) => Some(*number),
            _ => None,
        })
        .collect();
    let mut output = Vec::with_capacity(rows.len());
    for row in rows.iter() {
        let code = column.codes[*row as usize] as usize;
        match numbers[code] {
            Some(number) => output.push(number),
            None if code == 0 => {}
            None => return Err(text_total(&column.name)),
        }
    }
    Ok(output)
}

fn row_values(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Result<Vec<Scalar>, Fault> {
    let rel = a.table(0, eval)?;
    let node = a.need(1)?;
    let mut output = Vec::with_capacity(rel.len());
    eval.each(&rel, |eval, _| {
        output.push(eval.value(node)?);
        Ok(())
    })?;
    Ok(output)
}

fn row_numbers(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Result<Vec<f64>, Fault> {
    let mut output = Vec::new();
    for value in row_values(eval, a)? {
        output.extend(value.number()?);
    }
    Ok(output)
}

fn loose(value: &Scalar) -> Result<f64, Fault> {
    match value {
        Scalar::Text(_) => Ok(0.0),
        other => other.number_or_zero(),
    }
}

fn count(values: &[Scalar], test: impl Fn(&Scalar) -> bool) -> Out {
    match values.iter().filter(|own| test(own)).count() {
        0 => blank(),
        count => number(count as f64),
    }
}

fn distinct(eval: &mut Eval<'_>, a: &[Option<Node>], with_blank: bool) -> Out {
    let place = a.place(0)?;
    let rows = eval.context.visible(eval.data, place.0);
    let column = eval.data.column(place);
    let mut seen = Codes::empty(column.values.len());
    for row in rows.iter() {
        seen.insert(column.codes[*row as usize]);
    }
    let has_blank = seen.has(0) || eval.context.shows_blank(eval.data, place.0);
    let count = seen.iter().filter(|code| *code != 0).count();
    match count + usize::from(with_blank && has_blank) {
        0 => blank(),
        count => number(count as f64),
    }
}

fn best(values: Vec<Scalar>, largest: bool) -> Result<Scalar, Fault> {
    let mut output = Scalar::Blank;
    for value in values {
        if value.is_blank() {
            continue;
        }
        let order = value.rank(&output);
        if output.is_blank()
            || (if largest {
                order.is_gt()
            } else {
                order.is_lt()
            })
        {
            output = value;
        }
    }
    Ok(output)
}

/// Один аргумент — итог по столбцу, два — большее или меньшее из значений.
fn extreme(eval: &mut Eval<'_>, a: &[Option<Node>], largest: bool) -> Out {
    if a.len() == 2 {
        let (x, y) = (a.value(0, eval)?, a.value(1, eval)?);
        let order = x.order(&y)?;
        let first = if largest {
            order.is_ge()
        } else {
            order.is_le()
        };
        return Ok(if first { x } else { y }.into());
    }
    let values = column_values(eval, a)?;
    Ok(best(values, largest)?.into())
}

/// `ASC` и `DESC` пишут словом, числом или логическим значением.
pub(super) fn is_ascending(
    a: &[Option<Node>],
    at: usize,
    eval: &mut Eval<'_>,
) -> Result<bool, Fault> {
    Ok(match (a.node(at), a.word(at)) {
        (None, _) => false,
        (_, Some("ASC")) => true,
        (_, Some("DESC")) => false,
        (Some(node), _) => eval.value(node)?.logical()?,
    })
}

fn rank(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Out {
    let node = a.need(1)?;
    let value = match a.node(2) {
        Some(own) => eval.value(own)?,
        // Без значения берётся то же выражение в текущем контексте.
        None => eval.value(node)?,
    };
    let is_ascending = is_ascending(a, 3, eval)?;
    let is_dense = a.word(4) == Some("DENSE");
    let mut others = row_values(eval, &a[..2])?;
    if is_dense {
        let mut seen = std::collections::HashSet::new();
        others.retain(|own| seen.insert(own.key()));
    }
    let mut ahead = Sum::default();
    for other in &others {
        let order = other.order(&value)?;
        // Числа, равные до 15 знаков, делят место.
        let is_same = match (other.number(), value.number()) {
            (Ok(Some(a)), Ok(Some(b))) => numeric::round15(a) == numeric::round15(b),
            _ => order.is_eq(),
        };
        let is_ahead = if is_ascending {
            order.is_lt()
        } else {
            order.is_gt()
        };
        if is_ahead && !is_same {
            ahead.add(1.0);
        }
    }
    number(ahead.value() + 1.0)
}

/// Факториал для скалярных функций.
pub(super) fn factorial(value: f64) -> Option<f64> {
    (0.0..=170.0)
        .contains(&value)
        .then(|| special::factorial(value as u32))
}
