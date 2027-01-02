//! Математика, тригонометрия и округление.

use super::Row;
use crate::coerce;
use crate::eval::Call;
use crate::numeric::{self, Sum, special};
use crate::value::{Array, ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

const INTEGER_LIMIT: f64 = 9_007_199_254_740_992.0; // 2^53

pub(super) const TABLE: &[Row] = &[
    ("ABS", "s", |c| real(c, f64::abs)),
    ("ACOS", "s", |c| real(c, f64::acos)),
    ("ACOSH", "s", |c| real(c, f64::acosh)),
    ("ACOT", "s", |c| {
        real(c, |x| std::f64::consts::FRAC_PI_2 - x.atan())
    }),
    ("ACOTH", "s", |c| {
        real(c, |x| {
            if x.abs() > 1.0 {
                (1.0 / x).atanh()
            } else {
                f64::NAN
            }
        })
    }),
    ("ASIN", "s", |c| real(c, f64::asin)),
    ("ASINH", "s", |c| real(c, f64::asinh)),
    ("ATAN", "s", |c| real(c, f64::atan)),
    ("ATAN2", "ss", atan2),
    ("ATANH", "s", |c| {
        real(c, |x| if x.abs() < 1.0 { x.atanh() } else { f64::NAN })
    }),
    ("COS", "s", |c| trigonometric(c, f64::cos)),
    ("COSH", "s", |c| real(c, f64::cosh)),
    ("COT", "s", |c| inverse(c, f64::tan)),
    ("COTH", "s", |c| inverse(c, f64::tanh)),
    ("CSC", "s", |c| inverse(c, f64::sin)),
    ("CSCH", "s", |c| inverse(c, f64::sinh)),
    ("SEC", "s", |c| inverse(c, f64::cos)),
    ("SECH", "s", |c| inverse(c, f64::cosh)),
    ("SIN", "s", |c| trigonometric(c, f64::sin)),
    ("SINH", "s", |c| real(c, f64::sinh)),
    ("TAN", "s", |c| trigonometric(c, f64::tan)),
    ("TANH", "s", |c| real(c, f64::tanh)),
    ("DEGREES", "s", |c| real(c, f64::to_degrees)),
    ("RADIANS", "s", |c| real(c, f64::to_radians)),
    ("EXP", "s", |c| real(c, f64::exp)),
    ("LN", "s", |c| {
        real(c, |x| if x > 0.0 { x.ln() } else { f64::NAN })
    }),
    ("LOG10", "s", |c| {
        real(c, |x| if x > 0.0 { x.log10() } else { f64::NAN })
    }),
    ("LOG", "ss?", log),
    ("PI", "", |_| Ok(Value::Number(std::f64::consts::PI))),
    ("POWER", "ss", |c| {
        Ok(crate::eval::power(c.number(0)?, c.number(1)?))
    }),
    ("SQRT", "s", |c| real(c, f64::sqrt)),
    ("SQRTPI", "s", |c| {
        real(c, |x| (x * std::f64::consts::PI).sqrt())
    }),
    ("SIGN", "s", |c| {
        real(c, |x| if x == 0.0 { 0.0 } else { x.signum() })
    }),
    ("INT", "s", |c| {
        real(c, |x| numeric::round15(x).floor().max(x.floor()))
    }),
    ("TRUNC", "ss?", |c| digits(c, numeric::round_down)),
    ("ROUND", "ss", |c| digits(c, numeric::round)),
    ("ROUNDUP", "ss", |c| digits(c, numeric::round_up)),
    ("ROUNDDOWN", "ss", |c| digits(c, numeric::round_down)),
    ("MROUND", "ss", mround),
    ("EVEN", "s", |c| real(c, |x| parity(x, 0.0))),
    ("ODD", "s", |c| real(c, |x| parity(x, 1.0))),
    ("CEILING", "ss", |c| legacy_multiple(c, true)),
    ("FLOOR", "ss", |c| legacy_multiple(c, false)),
    ("CEILING.MATH", "ss?s?", |c| math_multiple(c, true)),
    ("FLOOR.MATH", "ss?s?", |c| math_multiple(c, false)),
    ("CEILING.PRECISE", "ss?", |c| precise_multiple(c, f64::ceil)),
    ("ISO.CEILING", "ss?", |c| precise_multiple(c, f64::ceil)),
    ("FLOOR.PRECISE", "ss?", |c| precise_multiple(c, f64::floor)),
    ("MOD", "ss", modulo),
    ("QUOTIENT", "ss", quotient),
    ("GCD", "r+", |c| divisors(c, gcd)),
    ("LCM", "r+", |c| {
        divisors(c, |a, b| {
            if a == 0.0 || b == 0.0 {
                0.0
            } else if a > INTEGER_LIMIT {
                // НОК уже вышел за предел. Ноль в следующем аргументе
                // всё ещё может обнулить результат.
                a
            } else {
                a / gcd(a, b) * b
            }
        })
    }),
    ("FACT", "s", factorial),
    ("FACTDOUBLE", "s", double_factorial),
    ("COMBIN", "ss", |c| {
        let (n, k) = counts(c.number(0)?, c.number(1)?)?;
        if k > n {
            Err(ErrorKind::Num)
        } else {
            Ok(Value::number(special::choose(n, k)))
        }
    }),
    ("COMBINA", "ss", |c| {
        let (n, k) = (c.number(0)?, c.number(1)?);
        // Если обе целые части нулевые, Excel принимает и дроби из (-1, 0).
        if n.trunc() == 0.0 && k.trunc() == 0.0 {
            return Ok(Value::Number(1.0));
        }
        let (n, k) = counts(n, k)?;
        if n == 0.0 && k > 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number(if k == 0.0 {
            1.0
        } else {
            special::choose(n + k - 1.0, k)
        }))
    }),
    ("PERMUT", "ss", |c| {
        let (n, k) = counts(c.number(0)?, c.number(1)?)?;
        if k > n || k > 170.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number(
            (0..k as u64).map(|step| n - step as f64).product(),
        ))
    }),
    ("PERMUTATIONA", "ss", |c| {
        let (n, k) = counts(c.number(0)?, c.number(1)?.trunc())?;
        Ok(Value::number(n.powf(k)))
    }),
    ("MULTINOMIAL", "r+", multinomial),
    ("SERIESSUM", "sssr", series_sum),
    ("RAND", "", |c| Ok(Value::Number(c.random()))),
    ("RANDBETWEEN", "ss", random_between),
    ("ROMAN", "ss?", roman),
    ("ARABIC", "s", arabic),
    ("BASE", "sss?", base),
    ("DECIMAL", "ss", decimal),
    ("MDETERM", "a", determinant),
    ("MINVERSE", "a", inverse_matrix),
    ("MMULT", "aa", multiply),
    ("MUNIT", "s", unit_matrix),
    ("SUMSQ", "r+", |c| {
        let mut total = Sum::default();
        c.visit_numbers(0, |x| total.add(x * x))?;
        Ok(Value::number(total.value()))
    }),
    ("SUMPRODUCT", "a+", sum_product),
    ("SUMX2MY2", "aa", |c| pairwise(c, |x, y| x * x - y * y)),
    ("SUMX2PY2", "aa", |c| pairwise(c, |x, y| x * x + y * y)),
    ("SUMXMY2", "aa", |c| pairwise(c, |x, y| (x - y) * (x - y))),
];

fn real(call: &mut Call<'_, '_>, function: fn(f64) -> f64) -> Output {
    Ok(Value::number(function(call.number(0)?)))
}

/// Аргументы от 2^27 Excel не принимает.
fn trigonometric(call: &mut Call<'_, '_>, function: fn(f64) -> f64) -> Output {
    let x = call.number(0)?;
    if x.abs() >= 134_217_728.0 {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(function(x)))
}

fn inverse(call: &mut Call<'_, '_>, function: fn(f64) -> f64) -> Output {
    let x = call.number(0)?;
    if x.abs() >= 134_217_728.0 {
        return Err(ErrorKind::Num);
    }
    let value = function(x);
    if value == 0.0 {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(1.0 / value))
}

fn atan2(call: &mut Call<'_, '_>) -> Output {
    let (x, y) = (call.number(0)?, call.number(1)?);
    if x == 0.0 && y == 0.0 {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(y.atan2(x)))
}

fn log(call: &mut Call<'_, '_>) -> Output {
    let x = call.number(0)?;
    let base = call.number_or(1, 10.0)?;
    if x <= 0.0 || base <= 0.0 {
        return Err(ErrorKind::Num);
    }
    if base == 1.0 {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(if base == 10.0 {
        x.log10()
    } else if base == 2.0 {
        x.log2()
    } else {
        x.ln() / base.ln()
    }))
}

fn digits(call: &mut Call<'_, '_>, function: fn(f64, i32) -> f64) -> Output {
    let x = call.number(0)?;
    let digits = call.integer_or(1, 0)?.clamp(-400, 400) as i32;
    Ok(Value::number(function(x, digits)))
}

/// Частное, в котором погрешность деления не создаёт лишний шаг: `0.6/0.2`.
fn steps(x: f64, step: f64) -> f64 {
    let ratio = x / step;
    if coerce::same_number(ratio, ratio.round()) {
        ratio.round()
    } else {
        ratio
    }
}

fn mround(call: &mut Call<'_, '_>) -> Output {
    let (x, multiple) = (call.number(0)?, call.number(1)?);
    if multiple == 0.0 || x == 0.0 {
        return Ok(Value::Number(0.0));
    }
    if x.signum() != multiple.signum() {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(numeric::round15(
        steps(x, multiple).round() * multiple,
    )))
}

fn parity(x: f64, remainder: f64) -> f64 {
    let mut whole = x.abs().ceil();
    if whole % 2.0 != remainder {
        whole += 1.0;
    }
    if x < 0.0 { -whole } else { whole }
}

fn legacy_multiple(call: &mut Call<'_, '_>, up: bool) -> Output {
    let (x, step) = (call.number(0)?, call.number(1)?);
    if x == 0.0 {
        return Ok(Value::Number(0.0));
    }
    if step == 0.0 {
        return if up {
            Ok(Value::Number(0.0))
        } else {
            Err(ErrorKind::Div0)
        };
    }
    if x > 0.0 && step < 0.0 {
        return Err(ErrorKind::Num);
    }
    let ratio = steps(x, step);
    let whole = if up { ratio.ceil() } else { ratio.floor() };
    Ok(Value::number(numeric::round15(whole * step)))
}

fn math_multiple(call: &mut Call<'_, '_>, up: bool) -> Output {
    let x = call.number(0)?;
    let step = call.number_or(1, 1.0)?.abs();
    let mode = call.number_or(2, 0.0)?;
    if step == 0.0 || x == 0.0 {
        return Ok(Value::Number(0.0));
    }
    let ratio = steps(x, step);
    // Ненулевой режим меняет направление для отрицательных чисел.
    let up = up != (x < 0.0 && mode != 0.0);
    let whole = if up { ratio.ceil() } else { ratio.floor() };
    Ok(Value::number(numeric::round15(whole * step)))
}

fn precise_multiple(call: &mut Call<'_, '_>, round: fn(f64) -> f64) -> Output {
    let x = call.number(0)?;
    let step = call.number_or(1, 1.0)?.abs();
    if step == 0.0 {
        return Ok(Value::Number(0.0));
    }
    Ok(Value::number(numeric::round15(
        round(steps(x, step)) * step,
    )))
}

fn modulo(call: &mut Call<'_, '_>) -> Output {
    let (x, divisor) = (call.number(0)?, call.number(1)?);
    if divisor == 0.0 {
        return Err(ErrorKind::Div0);
    }
    // В Excel 16.118.1 граница относится к модулю частного. Предварительное
    // округление до целого теряет остаток от деления на десятичную дробь.
    if (x / divisor).abs() >= 1_125_900_000_000.0 {
        return Err(ErrorKind::Num);
    }
    let mut remainder = x % divisor;
    if remainder != 0.0 && remainder.signum() != divisor.signum() {
        remainder += divisor;
        if remainder == divisor {
            remainder = 0.0;
        }
    }
    Ok(Value::number(remainder))
}

fn quotient(call: &mut Call<'_, '_>) -> Output {
    let (x, divisor) = (call.number(0)?, call.number(1)?);
    if divisor == 0.0 {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(steps(x, divisor).trunc()))
}

fn gcd(mut a: f64, mut b: f64) -> f64 {
    while b != 0.0 {
        (a, b) = (b, a % b);
    }
    a
}

/// GCD, LCM и MULTINOMIAL преобразуют и текст внутри диапазона,
/// но не принимают логические значения даже в прямых аргументах.
fn visit_counts(call: &mut Call<'_, '_>, mut action: impl FnMut(f64)) -> Result<(), ErrorKind> {
    let language = call.language();
    for index in 0..call.len() {
        call.visit(index, |value, _| {
            if matches!(value, Value::Bool(_)) {
                return Err(ErrorKind::Value);
            }
            action(coerce::to_number(value, language)?);
            Ok(())
        })?;
    }
    Ok(())
}

fn divisors(call: &mut Call<'_, '_>, combine: fn(f64, f64) -> f64) -> Output {
    let mut total = None;
    let mut invalid = false;
    visit_counts(call, |x| {
        invalid |= !(0.0..=INTEGER_LIMIT).contains(&x);
        if !invalid {
            let n = x.trunc();
            total = Some(total.map_or(n, |prev| combine(prev, n)));
        }
    })?;
    let value = total.unwrap_or(0.0);
    if invalid || value > INTEGER_LIMIT {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(value))
}

fn counts(n: f64, k: f64) -> Result<(f64, f64), ErrorKind> {
    if n < 0.0 || k < 0.0 || n.trunc() > 2_147_483_647.0 || k.trunc() > 2_147_483_647.0 {
        return Err(ErrorKind::Num);
    }
    Ok((n.trunc(), k.trunc()))
}

fn factorial(call: &mut Call<'_, '_>) -> Output {
    let n = call.number(0)?;
    if !(0.0..171.0).contains(&n) {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(special::factorial(n as u32)))
}

fn double_factorial(call: &mut Call<'_, '_>) -> Output {
    let n = call.number(0)?;
    if !(-1.0..301.0).contains(&n) {
        return Err(ErrorKind::Num);
    }
    let mut total = 1.0;
    let mut step = n.trunc();
    while step > 1.0 {
        total *= step;
        step -= 2.0;
    }
    Ok(Value::number(total))
}

fn multinomial(call: &mut Call<'_, '_>) -> Output {
    let mut total = 0.0;
    let mut result = 1.0;
    let mut failed = false;
    visit_counts(call, |x| {
        total += x.trunc();
        // В Excel ограничен факториал суммы, даже если итог мал.
        failed |= x < 0.0 || total > 170.0;
        if !failed {
            result *= special::choose(total, x.trunc());
        }
    })?;
    if failed {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(result))
}

fn series_sum(call: &mut Call<'_, '_>) -> Output {
    let (x, n, m) = (call.number(0)?, call.number(1)?, call.number(2)?);
    let mut total = Sum::default();
    let mut power = n;
    for coefficient in call.numbers(3)? {
        total.add(coefficient * x.powf(power));
        power += m;
    }
    Ok(Value::number(total.value()))
}

fn random_between(call: &mut Call<'_, '_>) -> Output {
    let (low, high) = (call.number(0)?.ceil(), call.number(1)?.floor());
    if low > high {
        return Err(ErrorKind::Num);
    }
    let random = call.random();
    Ok(Value::number(low + (random * (high - low + 1.0)).floor()))
}

fn roman(call: &mut Call<'_, '_>) -> Output {
    let number = call.number(0)?.trunc();
    let form = match call.value(1) {
        Value::Bool(true) | Value::Missing => 0,
        Value::Bool(false) => 4,
        _ => call.integer(1)?,
    };
    if !(0.0..=3999.0).contains(&number) || !(0..=4).contains(&form) {
        return Err(ErrorKind::Value);
    }
    const SYMBOLS: [(u32, char); 7] = [
        (1000, 'M'),
        (500, 'D'),
        (100, 'C'),
        (50, 'L'),
        (10, 'X'),
        (5, 'V'),
        (1, 'I'),
    ];
    let mut rest = number as u32;
    let mut text = String::new();
    for decade in (0..SYMBOLS.len()).step_by(2) {
        let (unit, symbol) = SYMBOLS[decade];
        let digit = rest / unit;
        if digit % 5 != 4 {
            if digit >= 5 {
                text.push(SYMBOLS[decade - 1].1);
            }
            text.extend((0..digit % 5).map(|_| symbol));
            rest %= unit;
            continue;
        }
        // Цифры 4 и 9 пишутся вычитанием. Чем выше форма, тем меньший символ
        // разрешено ставить перед большим.
        let (large, after) = SYMBOLS[if digit == 4 { decade - 1 } else { decade - 2 }];
        let smallest = (decade + form as usize).min(SYMBOLS.len() - 1);
        let (small, before) = SYMBOLS[decade..=smallest]
            .iter()
            .take_while(|(small, _)| large - small <= rest)
            .last()
            .copied()
            .unwrap_or(SYMBOLS[decade]);
        text.push(before);
        text.push(after);
        rest -= large - small;
    }
    Ok(Value::from(text))
}

fn arabic(call: &mut Call<'_, '_>) -> Output {
    let text = call.text(0)?.trim().to_uppercase();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.as_str()),
    };
    if digits.chars().count() > 255 {
        return Err(ErrorKind::Value);
    }
    let mut total = 0i64;
    let mut largest = 0i64;
    for symbol in digits.chars().rev() {
        let value = match symbol {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1000,
            _ => return Err(ErrorKind::Value),
        };
        if value < largest {
            total -= value;
        } else {
            total += value;
            largest = value;
        }
    }
    Ok(Value::number(if negative { -total } else { total } as f64))
}

fn base(call: &mut Call<'_, '_>) -> Output {
    let (number, radix) = (call.number(0)?.trunc(), call.integer(1)?);
    let length = call.integer_or(2, 0)?;
    if !(0.0..9_007_199_254_740_992.0).contains(&number)
        || !(2..=36).contains(&radix)
        || !(0..=255).contains(&length)
    {
        return Err(ErrorKind::Num);
    }
    let mut rest = number as u64;
    let mut digits = Vec::new();
    while rest > 0 {
        let digit = (rest % radix as u64) as u32;
        digits.push(
            char::from_digit(digit, 36)
                .unwrap_or('0')
                .to_ascii_uppercase(),
        );
        rest /= radix as u64;
    }
    while digits.len() < (length as usize).max(1) {
        digits.push('0');
    }
    Ok(Value::from(digits.into_iter().rev().collect::<String>()))
}

fn decimal(call: &mut Call<'_, '_>) -> Output {
    let text = call.text(0)?;
    let radix = call.integer(1)?;
    if !(2..=36).contains(&radix) || text.len() > 255 {
        return Err(ErrorKind::Num);
    }
    let mut body = text.trim().to_lowercase();
    if radix == 16 {
        body = body
            .trim_start_matches("0x")
            .trim_end_matches('h')
            .to_owned();
    } else if radix == 2 {
        body = body.trim_end_matches('b').to_owned();
    }
    let mut total = 0.0;
    for symbol in body.chars() {
        let digit = symbol.to_digit(radix as u32).ok_or(ErrorKind::Num)?;
        total = total * radix as f64 + f64::from(digit);
    }
    Ok(Value::number(total))
}

/// Приводит матрицу к треугольному виду, возвращает определитель.
fn eliminate(size: usize, width: usize, cells: &mut [f64]) -> f64 {
    let mut determinant = 1.0;
    for column in 0..size {
        let pivot = (column..size)
            .max_by(|a, b| {
                cells[a * width + column]
                    .abs()
                    .total_cmp(&cells[b * width + column].abs())
            })
            .unwrap_or(column);
        if cells[pivot * width + column] == 0.0 {
            return 0.0;
        }
        if pivot != column {
            for at in 0..width {
                cells.swap(pivot * width + at, column * width + at);
            }
            determinant = -determinant;
        }
        determinant *= cells[column * width + column];
        for row in column + 1..size {
            let factor = cells[row * width + column] / cells[column * width + column];
            if factor != 0.0 {
                for at in column..width {
                    cells[row * width + at] -= factor * cells[column * width + at];
                }
            }
        }
    }
    determinant
}

fn determinant(call: &mut Call<'_, '_>) -> Output {
    let (rows, columns, mut cells) = call.number_matrix(0)?;
    if rows != columns {
        return Err(ErrorKind::Value);
    }
    Ok(Value::number(eliminate(rows, columns, &mut cells)))
}

fn inverse_matrix(call: &mut Call<'_, '_>) -> Output {
    let (size, columns, cells) = call.number_matrix(0)?;
    if size != columns {
        return Err(ErrorKind::Value);
    }
    let width = size * 2;
    let mut work = vec![0.0; size * width];
    for row in 0..size {
        work[row * width..row * width + size].copy_from_slice(&cells[row * size..(row + 1) * size]);
        work[row * width + size + row] = 1.0;
    }
    let scale = cells.iter().fold(0.0f64, |most, x| most.max(x.abs()));
    let determinant = eliminate(size, width, &mut work);
    let smallest = (0..size)
        .map(|i| work[i * width + i].abs())
        .fold(f64::INFINITY, f64::min);
    if determinant == 0.0 || smallest <= scale * 1e-16 {
        return Err(ErrorKind::Num);
    }
    for row in (0..size).rev() {
        for at in size..width {
            let tail: f64 = (row + 1..size)
                .map(|k| work[row * width + k] * work[k * width + at])
                .sum();
            work[row * width + at] = (work[row * width + at] - tail) / work[row * width + row];
        }
    }
    Ok(Value::array(Array::from_fn(size, size, |row, column| {
        Value::number(work[row * width + size + column])
    })))
}

fn multiply(call: &mut Call<'_, '_>) -> Output {
    let (rows, inner, a) = call.number_matrix(0)?;
    let (height, columns, b) = call.number_matrix(1)?;
    if inner != height {
        return Err(ErrorKind::Value);
    }
    Ok(Value::array(Array::from_fn(
        rows,
        columns,
        |row, column| {
            Value::number(numeric::sum(
                (0..inner).map(|k| a[row * inner + k] * b[k * columns + column]),
            ))
        },
    )))
}

fn unit_matrix(call: &mut Call<'_, '_>) -> Output {
    let size = call.integer(0)?;
    if !(1..=2000).contains(&size) {
        return Err(ErrorKind::Value);
    }
    let size = size as usize;
    Ok(Value::array(Array::from_fn(size, size, |row, column| {
        Value::Number(f64::from(u8::from(row == column)))
    })))
}

fn sum_product(call: &mut Call<'_, '_>) -> Output {
    let first = call.array(0)?;
    let mut products: Vec<f64> = vec![1.0; first.len()];
    for index in 0..call.len() {
        let array = call.array(index)?;
        if array.rows() != first.rows() || array.columns() != first.columns() {
            return Err(ErrorKind::Value);
        }
        for (product, cell) in products.iter_mut().zip(array.cells()) {
            *product *= match cell {
                Value::Number(x) => *x,
                Value::Error(kind) => return Err(*kind),
                // Одна ячейка — уже не массив, и текст в ней не пропускается.
                Value::Text(_) if first.len() == 1 => return Err(ErrorKind::Value),
                _ => 0.0,
            };
        }
    }
    Ok(Value::number(numeric::sum(products)))
}

fn pairwise(call: &mut Call<'_, '_>, function: fn(f64, f64) -> f64) -> Output {
    let pairs = call.pairs(0, 1)?;
    if pairs.is_empty() {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(numeric::sum(
        pairs.into_iter().map(|(x, y)| function(x, y)),
    )))
}
