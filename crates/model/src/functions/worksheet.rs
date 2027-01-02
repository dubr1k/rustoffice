//! Функции DAX, которые считаются так же, как на листе Excel: финансовые,
//! статистические, побитовые, гиперболические. Расчёт общий с листами.

use std::sync::atomic::{AtomicU64, Ordering};

use ro_calc::{Array, Value, worksheet_function};

use super::{Arguments, Function, blank, logical, number, plain};
use crate::eval::{Eval, Node, Out};
use crate::fault::Fault;
use crate::scalar::Scalar;

/// Функция с ответом-числом.
macro_rules! sheet {
    ($name:literal, $least:literal, $most:literal) => {
        plain($name, $least, $most, |eval, a| {
            number(computed($name, eval, a)?)
        })
    };
}

/// Функция с ответом-датой.
macro_rules! sheet_date {
    ($name:literal, $least:literal, $most:literal) => {
        plain($name, $least, $most, |eval, a| {
            Ok(Scalar::Date(computed($name, eval, a)?).into())
        })
    };
}

/// Функция одного числа: пустое значение остаётся пустым.
macro_rules! sheet_math {
    ($name:literal) => {
        plain($name, 1, 1, |eval, a| {
            if a.value(0, eval)?.is_blank() {
                return blank();
            }
            number(computed($name, eval, a)?)
        })
    };
}

macro_rules! is_kind {
    ($name:literal, $test:pat) => {
        plain($name, 1, 1, |eval, a| {
            logical(matches!(a.value(0, eval)?, $test))
        })
    };
}

pub(super) static TABLE: &[Function] = &[
    sheet!("ACCRINT", 6, 8),
    sheet!("ACCRINTM", 4, 5),
    sheet_math!("ACOSH"),
    sheet_math!("ACOT"),
    sheet_math!("ACOTH"),
    sheet!("AMORDEGRC", 6, 7),
    sheet!("AMORLINC", 6, 7),
    sheet_math!("ASINH"),
    sheet_math!("ATANH"),
    sheet!("BETA.DIST", 4, 6),
    sheet!("BETA.INV", 3, 5),
    sheet!("BITAND", 2, 2),
    sheet!("BITLSHIFT", 2, 2),
    sheet!("BITOR", 2, 2),
    sheet!("BITRSHIFT", 2, 2),
    sheet!("BITXOR", 2, 2),
    sheet!("CHISQ.DIST", 3, 3),
    sheet!("CHISQ.DIST.RT", 2, 2),
    sheet!("CHISQ.INV", 2, 2),
    sheet!("CHISQ.INV.RT", 2, 2),
    sheet!("COMBINA", 2, 2),
    sheet!("CONFIDENCE.NORM", 3, 3),
    sheet!("CONFIDENCE.T", 3, 3),
    sheet_math!("COSH"),
    sheet_math!("COT"),
    sheet_math!("COTH"),
    sheet!("COUPDAYBS", 3, 4),
    sheet!("COUPDAYS", 3, 4),
    sheet!("COUPDAYSNC", 3, 4),
    sheet_date!("COUPNCD", 3, 4),
    sheet!("COUPNUM", 3, 4),
    sheet_date!("COUPPCD", 3, 4),
    sheet!("CUMIPMT", 6, 6),
    sheet!("CUMPRINC", 6, 6),
    sheet!("DB", 4, 5),
    sheet!("DDB", 4, 5),
    sheet!("DISC", 4, 5),
    sheet!("DOLLARDE", 2, 2),
    sheet!("DOLLARFR", 2, 2),
    sheet!("DURATION", 5, 6),
    sheet!("EFFECT", 2, 2),
    // Журнала у модели нет, значение возвращается как есть.
    plain("EVALUATEANDLOG", 1, 3, |eval, a| eval.eval(a.need(0)?)),
    sheet!("EXPON.DIST", 3, 3),
    sheet!("FV", 3, 5),
    sheet!("INTRATE", 4, 5),
    sheet!("IPMT", 4, 6),
    plain("ISAFTER", 2, usize::MAX, |eval, a| after(eval, a, false)),
    is_kind!("ISBOOLEAN", Scalar::Logical(_)),
    is_kind!("ISDATETIME", Scalar::Date(_)),
    is_kind!("ISNUMERIC", Scalar::Number(_)),
    sheet!("ISO.CEILING", 1, 2),
    plain("ISONORAFTER", 2, usize::MAX, |eval, a| after(eval, a, true)),
    sheet!("ISPMT", 4, 4),
    is_kind!("ISSTRING", Scalar::Text(_)),
    sheet!("MDURATION", 5, 6),
    plain("NAMEOF", 1, 1, |eval, a| {
        let (table, column) = a.place(0)?;
        let table = &eval.data.tables[table];
        let name = format!(
            "'{}'[{}]",
            table.name.replace('\'', "''"),
            table.columns[column].name.replace(']', "]]")
        );
        Ok(Scalar::text(name).into())
    }),
    sheet!("NOMINAL", 2, 2),
    sheet!("NORM.DIST", 4, 4),
    sheet!("NORM.INV", 3, 3),
    sheet!("NORM.S.DIST", 2, 2),
    sheet!("NORM.S.INV", 1, 1),
    sheet!("NPER", 3, 5),
    sheet!("ODDFPRICE", 8, 9),
    sheet!("ODDFYIELD", 8, 9),
    sheet!("ODDLPRICE", 7, 8),
    sheet!("ODDLYIELD", 7, 8),
    plain("PATH", 2, 2, path),
    plain("PATHCONTAINS", 2, 2, |eval, a| {
        let path = a.name(0, eval)?;
        let item = a.name(1, eval)?;
        logical(path.split('|').any(|own| own == item))
    }),
    plain("PATHITEM", 2, 3, |eval, a| path_item(eval, a, false)),
    plain("PATHITEMREVERSE", 2, 3, |eval, a| path_item(eval, a, true)),
    plain("PATHLENGTH", 1, 1, |eval, a| {
        let path = a.name(0, eval)?;
        number(if path.is_empty() {
            0.0
        } else {
            path.split('|').count() as f64
        })
    }),
    sheet!("PDURATION", 3, 3),
    sheet!("PERMUT", 2, 2),
    sheet!("PMT", 3, 5),
    sheet!("POISSON.DIST", 3, 3),
    sheet!("PPMT", 4, 6),
    sheet!("PRICE", 6, 7),
    sheet!("PRICEDISC", 4, 5),
    sheet!("PRICEMAT", 5, 6),
    sheet!("PV", 3, 5),
    plain("RAND", 0, 0, |eval, _| number(random(eval))),
    plain("RANDBETWEEN", 2, 2, |eval, a| {
        let low = a.number_or(0, eval, 0.0)?.ceil();
        let high = a.number_or(1, eval, 0.0)?.floor();
        if low > high {
            return Err(refused("RANDBETWEEN"));
        }
        number(low + (random(eval) * (high - low + 1.0)).floor())
    }),
    sheet!("RATE", 3, 6),
    sheet!("RECEIVED", 4, 5),
    sheet!("RRI", 3, 3),
    sheet_math!("SINH"),
    sheet!("SLN", 3, 3),
    sheet_math!("SQRTPI"),
    sheet!("SYD", 4, 4),
    sheet!("T.DIST", 3, 3),
    sheet!("T.DIST.2T", 2, 2),
    sheet!("T.DIST.RT", 2, 2),
    sheet!("T.INV", 2, 2),
    sheet!("T.INV.2T", 2, 2),
    sheet_math!("TANH"),
    sheet!("TBILLEQ", 3, 3),
    sheet!("TBILLPRICE", 3, 3),
    sheet!("TBILLYIELD", 3, 3),
    plain("USERCULTURE", 0, 0, |eval, _| {
        Ok(Scalar::text(eval.data.language.pick("ru-RU", "en-US")).into())
    }),
    sheet!("VDB", 5, 7),
    plain("XIRR", 3, 5, |eval, a| {
        let (values, dates) = flows(eval, a)?;
        let mut arguments = vec![values, dates];
        if a.node(3).is_some() {
            arguments.push(Value::Number(a.number_or(3, eval, 0.1)?));
        }
        match (worksheet_function("XIRR", arguments), a.node(4)) {
            (Value::Number(rate), _) => number(rate),
            // Последний аргумент — ответ, когда ставка не нашлась.
            (_, Some(_)) => Ok(a.value(4, eval)?.into()),
            _ => Err(refused("XIRR")),
        }
    }),
    plain("XNPV", 4, 4, |eval, a| {
        let (values, dates) = flows(eval, a)?;
        let rate = Value::Number(a.number_or(3, eval, 0.0)?);
        match worksheet_function("XNPV", vec![rate, values, dates]) {
            Value::Number(value) => number(value),
            _ => Err(refused("XNPV")),
        }
    }),
    sheet!("YIELD", 6, 7),
    sheet!("YIELDDISC", 4, 5),
    sheet!("YIELDMAT", 5, 6),
];

fn refused(name: &str) -> Fault {
    Fault::new(
        format!("{name}: аргумент вне допустимой области"),
        format!("{name}: an argument is out of range or has the wrong type"),
    )
}

/// Значение для функции листа. Пустое в DAX — ноль.
fn cell(value: Scalar) -> Value {
    match value {
        Scalar::Blank => Value::Number(0.0),
        Scalar::Number(number) | Scalar::Date(number) => Value::Number(number),
        Scalar::Text(text) => Value::Text(text),
        Scalar::Logical(value) => Value::Bool(value),
    }
}

fn computed(name: &str, eval: &mut Eval<'_>, a: &[Option<Node>]) -> Result<f64, Fault> {
    let mut arguments = Vec::with_capacity(a.len());
    for at in 0..a.len() {
        arguments.push(match a.node(at) {
            Some(_) => cell(a.value(at, eval)?),
            None => Value::Missing,
        });
    }
    match worksheet_function(name, arguments) {
        Value::Number(value) => Ok(value),
        _ => Err(refused(name)),
    }
}

/// Платежи и их даты по строкам таблицы.
fn flows(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Result<(Value, Value), Fault> {
    let rel = a.table(0, eval)?;
    let (value, date) = (a.need(1)?, a.need(2)?);
    let (mut values, mut dates) = (Vec::new(), Vec::new());
    eval.each(&rel, |eval, _| {
        values.push(Value::Number(eval.value(value)?.number_or_zero()?));
        dates.push(Value::Number(eval.value(date)?.number_or_zero()?));
        Ok(())
    })?;
    if values.is_empty() {
        return Err(refused("XNPV"));
    }
    let column = |own| Value::array(Array::column(own));
    Ok((column(values), column(dates)))
}

/// Стоит ли первый набор значений после второго: тройки «значение, значение,
/// порядок», как в разбивке таблицы на страницы.
fn after(eval: &mut Eval<'_>, a: &[Option<Node>], is_same_fine: bool) -> Out {
    let mut at = 0;
    while at + 1 < a.len() {
        let order = a.value(at, eval)?.rank(&a.value(at + 1, eval)?);
        let is_descending = a
            .word(at + 2)
            .is_some_and(|own| own.eq_ignore_ascii_case("DESC"));
        let order = if is_descending {
            order.reverse()
        } else {
            order
        };
        if order.is_ne() {
            return logical(order.is_gt());
        }
        at += 3;
    }
    logical(is_same_fine)
}

/// Путь от корня до строки: `1|4|9`.
fn path(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Out {
    let (own, parent) = (a.place(0)?, a.place(1)?);
    if own.0 != parent.0 {
        return Err(Fault::new(
            "PATH: оба столбца должны быть из одной таблицы",
            "PATH: both columns must belong to the same table",
        ));
    }
    let mut value = a.value(0, eval)?;
    let (ids, parents) = (eval.data.column(own), eval.data.column(parent));
    let mut steps = Vec::new();
    while !value.is_blank() {
        let text = value.string().to_string();
        if steps.contains(&text) {
            return Err(Fault::new(
                format!("PATH: строка {text} подчинена сама себе"),
                format!("PATH: the row {text} is its own parent"),
            ));
        }
        steps.push(text);
        let row = ids.code(&value).and_then(|code| ids.rows_of(code).first());
        let Some(row) = row else {
            return Err(Fault::new(
                "PATH: родитель не найден в столбце ключей",
                "PATH: the parent is missing from the key column",
            ));
        };
        value = parents.value(*row).clone();
    }
    if steps.is_empty() {
        return blank();
    }
    steps.reverse();
    Ok(Scalar::text(steps.join("|")).into())
}

fn path_item(eval: &mut Eval<'_>, a: &[Option<Node>], from_end: bool) -> Out {
    let path = a.name(0, eval)?;
    let place = a.number_or(1, eval, 0.0)?;
    let items: Vec<&str> = path.split('|').filter(|own| !own.is_empty()).collect();
    if place < 1.0 || place > items.len() as f64 {
        return blank();
    }
    let place = place as usize;
    let item = if from_end {
        items[items.len() - place]
    } else {
        items[place - 1]
    };
    let is_whole = match a.word(2) {
        Some(word) => word.eq_ignore_ascii_case("INTEGER"),
        None => a.number_or(2, eval, 0.0)? == 1.0,
    };
    if !is_whole {
        return Ok(Scalar::text(item).into());
    }
    let value = item.trim().parse::<f64>();
    number(value.map_err(|_| refused("PATHITEM"))?)
}

/// Случайное число от нуля до единицы. Каждый вызов даёт новое.
fn random(eval: &Eval<'_>) -> f64 {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let mut own = eval.data.now.to_bits() ^ call.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    // Перемешивание splitmix64.
    own = (own ^ (own >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    own = (own ^ (own >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (own ^ (own >> 31)) as f64 / (u64::MAX as f64 + 1.0)
}
