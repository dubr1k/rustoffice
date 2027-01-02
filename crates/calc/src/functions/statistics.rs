//! Описательная статистика, ранги, процентили и проверки гипотез.

use super::Row;
use crate::coerce;
use crate::eval::Call;
use crate::numeric::distribution as dist;
use crate::numeric::moments::Paired;
use crate::numeric::regression::{Fit, fit};
use crate::numeric::{self, Sum, sum};
use crate::value::{Array, ErrorKind, Value};

type Output = Result<Value, ErrorKind>;
type Call2<'a, 'b, 'c> = &'a mut Call<'b, 'c>;

pub(super) const TABLE: &[Row] = &[
    ("AVERAGEA", "r+", |c| {
        let numbers = c.numbers_a(0)?;
        ratio(sum(numbers.iter().copied()), numbers.len() as f64)
    }),
    ("MINA", "r+", |c| extreme(c.numbers_a(0)?, f64::min)),
    ("MAXA", "r+", |c| extreme(c.numbers_a(0)?, f64::max)),
    ("MEDIAN", "r+", |c| {
        let numbers = sorted(c.numbers(0)?)?;
        Ok(Value::number(percentile(&numbers, 0.5)))
    }),
    ("VAR", "r+", |c| spread(c.numbers(0)?, true, false)),
    ("VAR.S", "r+", |c| spread(c.numbers(0)?, true, false)),
    ("VARP", "r+", |c| spread(c.numbers(0)?, false, false)),
    ("VAR.P", "r+", |c| spread(c.numbers(0)?, false, false)),
    ("VARA", "r+", |c| spread(c.numbers_a(0)?, true, false)),
    ("VARPA", "r+", |c| spread(c.numbers_a(0)?, false, false)),
    ("STDEV", "r+", |c| spread(c.numbers(0)?, true, true)),
    ("STDEV.S", "r+", |c| spread(c.numbers(0)?, true, true)),
    ("STDEVP", "r+", |c| spread(c.numbers(0)?, false, true)),
    ("STDEV.P", "r+", |c| spread(c.numbers(0)?, false, true)),
    ("STDEVA", "r+", |c| spread(c.numbers_a(0)?, true, true)),
    ("STDEVPA", "r+", |c| spread(c.numbers_a(0)?, false, true)),
    ("DEVSQ", "r+", |c| {
        let numbers = c.numbers(0)?;
        if numbers.is_empty() {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number(squares(&numbers)))
    }),
    ("AVEDEV", "r+", |c| {
        let numbers = c.numbers(0)?;
        if numbers.is_empty() {
            return Err(ErrorKind::Num);
        }
        let middle = mean(&numbers);
        Ok(Value::number(
            sum(numbers.iter().map(|x| (x - middle).abs())) / numbers.len() as f64,
        ))
    }),
    ("GEOMEAN", "r+", |c| {
        let numbers = positive(c.numbers(0)?)?;
        Ok(Value::number(
            (sum(numbers.iter().map(|x| x.ln())) / numbers.len() as f64).exp(),
        ))
    }),
    ("HARMEAN", "r+", |c| {
        let numbers = positive(c.numbers(0)?)?;
        Ok(Value::number(
            numbers.len() as f64 / sum(numbers.iter().map(|x| 1.0 / x)),
        ))
    }),
    ("SKEW", "r+", |c| skew(c.numbers(0)?, true)),
    ("SKEW.P", "r+", |c| skew(c.numbers(0)?, false)),
    ("KURT", "r+", kurtosis),
    ("MODE", "a+", mode),
    ("MODE.SNGL", "a+", mode),
    ("MODE.MULT", "a+", modes),
    ("TRIMMEAN", "rs", trimmed_mean),
    ("LARGE", "rr", |c| ordered(c, true)),
    ("SMALL", "rr", |c| ordered(c, false)),
    ("PERCENTILE", "rs", |c| percentile_of(c, false, 1.0)),
    ("PERCENTILE.INC", "rs", |c| percentile_of(c, false, 1.0)),
    ("PERCENTILE.EXC", "rs", |c| percentile_of(c, true, 1.0)),
    ("QUARTILE", "rs", |c| percentile_of(c, false, 4.0)),
    ("QUARTILE.INC", "rs", |c| percentile_of(c, false, 4.0)),
    ("QUARTILE.EXC", "rs", |c| percentile_of(c, true, 4.0)),
    ("PERCENTRANK", "rss?", |c| percent_rank(c, false)),
    ("PERCENTRANK.INC", "rss?", |c| percent_rank(c, false)),
    ("PERCENTRANK.EXC", "rss?", |c| percent_rank(c, true)),
    ("RANK", "srs?", |c| rank(c, false)),
    ("RANK.EQ", "srs?", |c| rank(c, false)),
    ("RANK.AVG", "srs?", |c| rank(c, true)),
    ("FREQUENCY", "aa", frequency),
    ("STANDARDIZE", "sss", |c| {
        let (x, mean, deviation) = (c.number(0)?, c.number(1)?, c.number(2)?);
        if deviation <= 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number((x - mean) / deviation))
    }),
    ("CORREL", "aa", |c| correlation(c, |r| r)),
    ("PEARSON", "aa", |c| correlation(c, |r| r)),
    ("RSQ", "aa", |c| correlation(c, |r| r * r)),
    ("COVAR", "aa", |c| covariance(c, 0.0)),
    ("COVARIANCE.P", "aa", |c| covariance(c, 0.0)),
    ("COVARIANCE.S", "aa", |c| covariance(c, 1.0)),
    ("SLOPE", "aa", |c| line(c, 0, 1, None)),
    ("INTERCEPT", "aa", |c| line(c, 0, 1, Some(0.))),
    ("STEYX", "aa", steyx),
    ("FORECAST", "saa", forecast),
    ("FORECAST.LINEAR", "saa", forecast),
    ("LINEST", "ra?s?s?", |c| estimate(c, false)),
    ("LOGEST", "ra?s?s?", |c| estimate(c, true)),
    ("TREND", "ra?a?s?", |c| predict(c, false)),
    ("GROWTH", "ra?a?s?", |c| predict(c, true)),
    ("PROB", "aas?s?", probability),
    ("CHITEST", "aa", chi_test),
    ("CHISQ.TEST", "aa", chi_test),
    ("FTEST", "aa", f_test),
    ("F.TEST", "aa", f_test),
    ("TTEST", "aass", t_test),
    ("T.TEST", "aass", t_test),
    ("ZTEST", "rss?", z_test),
    ("Z.TEST", "rss?", z_test),
    ("PERCENTOF", "rr", |c| {
        let part = sum(c.numbers_in(0)?);
        ratio(part, sum(c.numbers_in(1)?))
    }),
];

fn ratio(a: f64, b: f64) -> Output {
    if b == 0.0 {
        Err(ErrorKind::Div0)
    } else {
        Ok(Value::number(a / b))
    }
}

pub(super) fn mean(numbers: &[f64]) -> f64 {
    sum(numbers.iter().copied()) / numbers.len() as f64
}

/// Сумма квадратов отклонений с поправкой на погрешность среднего.
pub(super) fn squares(numbers: &[f64]) -> f64 {
    let middle = mean(numbers);
    let shift = sum(numbers.iter().map(|x| x - middle));
    let total = sum(numbers.iter().map(|x| (x - middle) * (x - middle)));
    (total - shift * shift / numbers.len() as f64).max(0.0)
}

fn extreme(numbers: Vec<f64>, pick: fn(f64, f64) -> f64) -> Output {
    Ok(Value::number(
        numbers.into_iter().reduce(pick).unwrap_or(0.0),
    ))
}

fn sorted(mut numbers: Vec<f64>) -> Result<Vec<f64>, ErrorKind> {
    if numbers.is_empty() {
        return Err(ErrorKind::Num);
    }
    numbers.sort_by(f64::total_cmp);
    Ok(numbers)
}

fn positive(numbers: Vec<f64>) -> Result<Vec<f64>, ErrorKind> {
    if numbers.is_empty() || numbers.iter().any(|x| *x <= 0.0) {
        return Err(ErrorKind::Num);
    }
    Ok(numbers)
}

/// Дисперсия или стандартное отклонение, по выборке или по генеральной совокупности.
pub(super) fn spread(numbers: Vec<f64>, sample: bool, root: bool) -> Output {
    let divisor = numbers.len() as f64 - f64::from(u8::from(sample));
    if divisor <= 0.0 {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(numeric::moments::spread(
        &numbers, divisor, root,
    )))
}

fn skew(numbers: Vec<f64>, sample: bool) -> Output {
    let n = numbers.len() as f64;
    if n < 3.0 {
        return Err(ErrorKind::Div0);
    }
    let middle = mean(&numbers);
    let deviation = (squares(&numbers) / if sample { n - 1.0 } else { n }).sqrt();
    if deviation == 0.0 {
        return Err(ErrorKind::Div0);
    }
    let cubes = sum(numbers.iter().map(|x| ((x - middle) / deviation).powi(3)));
    Ok(Value::number(if sample {
        cubes * n / ((n - 1.0) * (n - 2.0))
    } else {
        cubes / n
    }))
}

fn kurtosis(call: Call2<'_, '_, '_>) -> Output {
    let numbers = call.numbers(0)?;
    let n = numbers.len() as f64;
    if n < 4.0 {
        return Err(ErrorKind::Div0);
    }
    let middle = mean(&numbers);
    let deviation = (squares(&numbers) / (n - 1.0)).sqrt();
    if deviation == 0.0 {
        return Err(ErrorKind::Div0);
    }
    let fourth = sum(numbers.iter().map(|x| ((x - middle) / deviation).powi(4)));
    let scale = n * (n + 1.0) / ((n - 1.0) * (n - 2.0) * (n - 3.0));
    Ok(Value::number(
        scale * fourth - 3.0 * (n - 1.0).powi(2) / ((n - 2.0) * (n - 3.0)),
    ))
}

/// Самые частые значения в порядке первого появления.
fn most_frequent(numbers: &[f64]) -> Result<Vec<f64>, ErrorKind> {
    let mut order: Vec<usize> = (0..numbers.len()).collect();
    order.sort_by(|a, b| numbers[*a].total_cmp(&numbers[*b]).then(a.cmp(b)));
    let groups: Vec<(usize, usize)> = order
        .chunk_by(|a, b| numbers[*a] == numbers[*b])
        .map(|group| (group.len(), group[0]))
        .collect();
    let most = groups.iter().map(|group| group.0).max().unwrap_or(0);
    if most < 2 {
        return Err(ErrorKind::Na);
    }
    let mut first: Vec<usize> = groups.iter().filter(|g| g.0 == most).map(|g| g.1).collect();
    first.sort_unstable();
    Ok(first.into_iter().map(|index| numbers[index]).collect())
}

pub(super) fn most_common(numbers: &[f64]) -> Output {
    Ok(Value::number(most_frequent(numbers)?[0]))
}

/// Excel пропускает текст и логические значения даже в прямых аргументах.
/// Одиночная пустая ячейка и пропуск аргумента дают ошибку на своём месте.
fn mode_numbers(call: Call2<'_, '_, '_>) -> Result<Vec<f64>, ErrorKind> {
    let mut numbers = Vec::new();
    for at in 0..call.len() {
        let single = matches!(call.raw(at), Value::Reference(areas)
            if areas.len() == 1 && areas[0].range.is_single());
        if call.is_missing(at) || single && call.value(at).is_blank() {
            return Err(ErrorKind::Value);
        }
        call.visit(at, |value, _| {
            match value {
                Value::Number(number) => numbers.push(*number),
                Value::Error(kind) => return Err(*kind),
                _ => {}
            }
            Ok(())
        })?;
    }
    Ok(numbers)
}

fn mode(call: Call2<'_, '_, '_>) -> Output {
    most_common(&mode_numbers(call)?)
}

fn modes(call: Call2<'_, '_, '_>) -> Output {
    let found = most_frequent(&mode_numbers(call)?)?;
    Ok(Value::array(Array::column(
        found.into_iter().map(Value::Number).collect(),
    )))
}

fn trimmed_mean(call: Call2<'_, '_, '_>) -> Output {
    let numbers = sorted(call.numbers_in(0)?)?;
    let share = call.number(1)?;
    if !(0.0..1.0).contains(&share) {
        return Err(ErrorKind::Num);
    }
    let cut = (numbers.len() as f64 * share / 2.0 + 1e-12).floor() as usize;
    Ok(Value::number(mean(&numbers[cut..numbers.len() - cut])))
}

fn ordered(call: Call2<'_, '_, '_>, largest: bool) -> Output {
    let mut numbers = sorted(call.numbers_in(0)?)?;
    if largest {
        numbers.reverse();
    }
    let language = call.language();
    let position = call.raw(1).clone();
    let position = call.evaluator.dereference(position);
    let pick = |k: &Value| match coerce::to_number(k, language) {
        Ok(k) => {
            let k = k.ceil();
            if k >= 1.0 && k <= numbers.len() as f64 {
                Value::Number(numbers[k as usize - 1])
            } else {
                Value::Error(ErrorKind::Num)
            }
        }
        Err(kind) => Value::Error(kind),
    };
    Ok(match &position {
        Value::Array(array) => Value::array(array.map(pick)),
        scalar => pick(scalar),
    })
}

pub(super) fn percentile(numbers: &[f64], share: f64) -> f64 {
    let position = share * (numbers.len() - 1) as f64;
    interpolate(numbers, position)
}

fn interpolate(numbers: &[f64], position: f64) -> f64 {
    let low = position.floor() as usize;
    let part = position - position.floor();
    match numbers.get(low + 1) {
        Some(next) if part > 0.0 => numbers[low] + part * (next - numbers[low]),
        _ => numbers[low],
    }
}

/// Процентиль или квартиль: `parts` — число долей (1 или 4).
pub(super) fn percentile_value(numbers: &[f64], k: f64, exclusive: bool) -> Output {
    if !(0.0..=1.0).contains(&k) {
        return Err(ErrorKind::Num);
    }
    if !exclusive {
        return Ok(Value::number(percentile(numbers, k)));
    }
    let position = k * (numbers.len() + 1) as f64 - 1.0;
    if position < -1e-12 || position > (numbers.len() - 1) as f64 + 1e-12 {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(interpolate(
        numbers,
        position.clamp(0.0, (numbers.len() - 1) as f64),
    )))
}

fn percentile_of(call: Call2<'_, '_, '_>, exclusive: bool, parts: f64) -> Output {
    let numbers = sorted(call.numbers_in(0)?)?;
    let mut k = call.number(1)?;
    if parts != 1.0 {
        k = k.trunc();
    }
    percentile_value(&numbers, k / parts, exclusive)
}

fn percent_rank(call: Call2<'_, '_, '_>, exclusive: bool) -> Output {
    let numbers = sorted(call.numbers_in(0)?)?;
    let x = call.number(1)?;
    let digits = call.integer_or(2, 3)?;
    if digits < 1 {
        return Err(ErrorKind::Num);
    }
    let last = numbers.len() - 1;
    if x < numbers[0] || x > numbers[last] {
        return Err(ErrorKind::Na);
    }
    let below = numbers.partition_point(|known| *known < x);
    let position = if numbers[below] == x {
        below as f64
    } else {
        let (low, high) = (numbers[below - 1], numbers[below]);
        (below - 1) as f64 + (x - low) / (high - low)
    };
    let share = if exclusive {
        (position + 1.0) / (numbers.len() + 1) as f64
    } else if last == 0 {
        1.0
    } else {
        position / last as f64
    };
    Ok(Value::number(numeric::round_down(
        share,
        digits.min(15) as i32,
    )))
}

fn rank(call: Call2<'_, '_, '_>, averaged: bool) -> Output {
    let x = call.number(0)?;
    call.areas(1)?;
    let numbers = call.numbers_in(1)?;
    let ascending = call.number_or(2, 0.0)? != 0.0;
    let same = numbers.iter().filter(|known| **known == x).count();
    if same == 0 {
        return Err(ErrorKind::Na);
    }
    let before = numbers
        .iter()
        .filter(|known| if ascending { **known < x } else { **known > x })
        .count();
    let shift = if averaged {
        (same - 1) as f64 / 2.0
    } else {
        0.0
    };
    Ok(Value::number(before as f64 + 1.0 + shift))
}

fn frequency(call: Call2<'_, '_, '_>) -> Output {
    // Логическое значение вместо данных Excel не принимает.
    if matches!(call.raw(0), Value::Bool(_)) {
        return Err(ErrorKind::Value);
    }
    let data = call.numbers_in(0)?;
    let bins = call.numbers_in(1)?;
    let mut order: Vec<usize> = (0..bins.len()).collect();
    order.sort_by(|a, b| bins[*a].total_cmp(&bins[*b]));
    let mut counts = vec![0.0; bins.len() + 1];
    for x in data {
        let slot = order.partition_point(|index| bins[*index] < x);
        counts[order.get(slot).copied().unwrap_or(bins.len())] += 1.0;
    }
    Ok(Value::array(Array::column(
        counts.into_iter().map(Value::Number).collect(),
    )))
}

fn correlation(call: Call2<'_, '_, '_>, finish: fn(f64) -> f64) -> Output {
    let pairs = call.pairs(0, 1)?;
    if pairs.is_empty() {
        return Err(ErrorKind::Div0);
    }
    let r = Paired::new(&pairs).correlation().ok_or(ErrorKind::Div0)?;
    Ok(Value::number(finish(r)))
}

fn covariance(call: Call2<'_, '_, '_>, lost: f64) -> Output {
    let pairs = call.pairs(0, 1)?;
    let divisor = pairs.len() as f64 - lost;
    if divisor <= 0.0 {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(Paired::new(&pairs).covariance(divisor)))
}

/// Без точки нужен сам наклон, в нуле — свободный член.
fn line(call: Call2<'_, '_, '_>, y: usize, x: usize, at: Option<f64>) -> Output {
    let pairs = call.pairs(y, x)?;
    if pairs.is_empty() {
        return Err(ErrorKind::Div0);
    }
    let model = Paired::new(&pairs);
    let result = match at {
        None => model.slope(),
        Some(x) => model.predict(x),
    };
    result.map(Value::number).ok_or(ErrorKind::Div0)
}

fn forecast(call: Call2<'_, '_, '_>) -> Output {
    let x = call.number(0)?;
    line(call, 1, 2, Some(x))
}

fn steyx(call: Call2<'_, '_, '_>) -> Output {
    let (y, x): (Vec<f64>, Vec<f64>) = call.pairs(0, 1)?.into_iter().unzip();
    if y.len() < 3 || squares(&x) == 0.0 {
        return Err(ErrorKind::Div0);
    }
    let fitted = fit(&[x], &y, true).ok_or(ErrorKind::Value)?;
    Ok(Value::number(fitted.y_error))
}

/// Данные регрессии: столбцы независимых переменных и значения `y`.
struct Data {
    y: Vec<f64>,
    x: Vec<Vec<f64>>,
    /// Наблюдения расположены в строке, а не в столбце.
    horizontal: bool,
}

fn regression_data(call: Call2<'_, '_, '_>, logarithm: bool) -> Result<Data, ErrorKind> {
    let (rows, columns, mut y) = call.number_matrix(0)?;
    if logarithm {
        if y.iter().any(|value| *value <= 0.0) {
            return Err(ErrorKind::Num);
        }
        y.iter_mut().for_each(|value| *value = value.ln());
    }
    let horizontal = rows == 1 && columns > 1;
    if call.is_missing(1) {
        let x = (1..=y.len()).map(|index| index as f64).collect();
        return Ok(Data {
            y,
            x: vec![x],
            horizontal,
        });
    }
    let (x_rows, x_columns, cells) = call.number_matrix(1)?;
    let x = if (x_rows, x_columns) == (rows, columns) {
        vec![cells]
    } else if columns == 1 && x_rows == rows {
        (0..x_columns)
            .map(|column| {
                (0..rows)
                    .map(|row| cells[row * x_columns + column])
                    .collect()
            })
            .collect()
    } else if rows == 1 && x_columns == columns {
        (0..x_rows)
            .map(|row| cells[row * x_columns..(row + 1) * x_columns].to_vec())
            .collect()
    } else {
        return Err(ErrorKind::Ref);
    };
    // Одно наблюдение и столбец факторов: каждая строка — свой фактор.
    let is_wide = rows * columns == 1 && x_rows > 1;
    Ok(Data {
        y,
        x,
        horizontal: horizontal || is_wide,
    })
}

fn fitted(data: &Data, with_intercept: bool) -> Result<Fit, ErrorKind> {
    let count = data.x.len();
    if count <= data.y.len() {
        return fit(&data.x, &data.y, with_intercept).ok_or(ErrorKind::Num);
    }
    // Факторов больше, чем наблюдений. Лишние получают ноль, а остаются те, у
    // которых значения больше: так отвечает Excel.
    let norm = |at: usize| sum(data.x[at].iter().map(|own| own * own));
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|a, b| norm(*b).total_cmp(&norm(*a)));
    let sorted: Vec<Vec<f64>> = order.iter().map(|at| data.x[*at].clone()).collect();
    let mut found = fit(&sorted, &data.y, with_intercept).ok_or(ErrorKind::Num)?;
    let restored = |own: &[f64]| {
        let mut output = vec![0.0; count];
        for (at, value) in order.iter().zip(own) {
            output[*at] = *value;
        }
        output
    };
    found.slopes = restored(&found.slopes);
    found.slope_errors = restored(&found.slope_errors);
    Ok(found)
}

fn estimate(call: Call2<'_, '_, '_>, logarithm: bool) -> Output {
    let data = regression_data(call, logarithm)?;
    let with_intercept = call.bool_or(2, true)?;
    let detailed = call.bool_or(3, false)?;
    let found = fitted(&data, with_intercept)?;
    let finish = |x: f64| if logarithm { x.exp() } else { x };
    let width = found.slopes.len() + 1;
    let mut cells: Vec<Value> = found
        .slopes
        .iter()
        .rev()
        .map(|slope| Value::number(finish(*slope)))
        .collect();
    cells.push(Value::number(finish(found.intercept)));
    if !detailed {
        return Ok(Value::array(Array::row(cells)));
    }
    cells.extend(
        found
            .slope_errors
            .iter()
            .rev()
            .map(|error| Value::number(*error)),
    );
    cells.push(if with_intercept {
        Value::number(found.intercept_error)
    } else {
        Value::Error(ErrorKind::Na)
    });
    for (first, second) in [
        (found.r_squared, found.y_error),
        (found.fisher, found.freedom),
        (found.regression, found.residual),
    ] {
        cells.push(Value::number(first));
        cells.push(Value::number(second));
        cells.extend((2..width).map(|_| Value::Error(ErrorKind::Na)));
    }
    Ok(Value::array(Array::new(5, width, cells)))
}

fn predict(call: Call2<'_, '_, '_>, logarithm: bool) -> Output {
    let data = regression_data(call, logarithm)?;
    let with_intercept = call.bool_or(3, true)?;
    let found = fitted(&data, with_intercept)?;
    let source = match (call.is_missing(2), call.is_missing(1)) {
        (false, _) => Some(call.number_matrix(2)?),
        (true, false) => Some(call.number_matrix(1)?),
        (true, true) => None,
    };
    let finish = |x: f64| Value::number(if logarithm { x.exp() } else { x });
    let Some((rows, columns, cells)) = source else {
        let values = data.x[0]
            .iter()
            .map(|x| finish(found.intercept + found.slopes[0] * x))
            .collect();
        return Ok(Value::array(if data.horizontal {
            Array::row(values)
        } else {
            Array::column(values)
        }));
    };
    let count = found.slopes.len();
    if count == 1 {
        let values = cells
            .iter()
            .map(|x| finish(found.intercept + found.slopes[0] * x))
            .collect();
        return Ok(Value::array(Array::new(rows, columns, values)));
    }
    let along_rows = !data.horizontal;
    let (points, width) = if along_rows {
        (rows, columns)
    } else {
        (columns, rows)
    };
    if width != count {
        return Err(ErrorKind::Ref);
    }
    let at = |point: usize, variable: usize| {
        if along_rows {
            cells[point * columns + variable]
        } else {
            cells[variable * columns + point]
        }
    };
    let values = (0..points)
        .map(|point| {
            finish(found.intercept + sum((0..count).map(|k| found.slopes[k] * at(point, k))))
        })
        .collect();
    Ok(Value::array(if along_rows {
        Array::column(values)
    } else {
        Array::row(values)
    }))
}

fn probability(call: Call2<'_, '_, '_>) -> Output {
    let pairs = call.pairs(0, 1)?;
    let mut total = Sum::default();
    for (_, share) in &pairs {
        if *share <= 0.0 || *share > 1.0 {
            return Err(ErrorKind::Num);
        }
        total.add(*share);
    }
    if (total.value() - 1.0).abs() > 1e-9 {
        return Err(ErrorKind::Num);
    }
    let low = call.number_or(2, 0.0)?;
    let high = call.number_or(3, low)?;
    Ok(Value::number(sum(pairs
        .iter()
        .filter(|(x, _)| (low..=high).contains(x))
        .map(|(_, share)| *share))))
}

fn chi_test(call: Call2<'_, '_, '_>) -> Output {
    let (rows, columns, actual) = call.number_matrix(0)?;
    let (other_rows, other_columns, expected) = call.number_matrix(1)?;
    if (rows, columns) != (other_rows, other_columns) || rows * columns == 1 {
        return Err(ErrorKind::Na);
    }
    if expected.contains(&0.0) {
        return Err(ErrorKind::Div0);
    }
    if expected.iter().any(|x| *x < 0.0) {
        return Err(ErrorKind::Num);
    }
    let statistic = sum(actual
        .iter()
        .zip(&expected)
        .map(|(a, e)| (a - e).powi(2) / e));
    let freedom = if rows == 1 || columns == 1 {
        rows * columns - 1
    } else {
        (rows - 1) * (columns - 1)
    };
    Ok(Value::number(dist::chi_squared_tail(
        statistic,
        freedom as f64,
    )))
}

fn f_test(call: Call2<'_, '_, '_>) -> Output {
    let (a, b) = (call.numbers_in(0)?, call.numbers_in(1)?);
    if a.len() < 2 || b.len() < 2 {
        return Err(ErrorKind::Div0);
    }
    let (freedom_a, freedom_b) = (a.len() as f64 - 1.0, b.len() as f64 - 1.0);
    let (variance_a, variance_b) = (squares(&a) / freedom_a, squares(&b) / freedom_b);
    if variance_a == 0.0 || variance_b == 0.0 {
        return Err(ErrorKind::Div0);
    }
    let tail = dist::fisher_tail(variance_a / variance_b, freedom_a, freedom_b);
    Ok(Value::number(2.0 * tail.min(1.0 - tail)))
}

fn t_test(call: Call2<'_, '_, '_>) -> Output {
    let tails = call.integer(2)?;
    let kind = call.integer(3)?;
    if !(1..=2).contains(&tails) || !(1..=3).contains(&kind) {
        return Err(ErrorKind::Num);
    }
    let (statistic, freedom) = if kind == 1 {
        let differences: Vec<f64> = call.pairs(0, 1)?.into_iter().map(|(a, b)| a - b).collect();
        let n = differences.len() as f64;
        let deviation = (squares(&differences) / (n - 1.0)).sqrt();
        (mean(&differences) / (deviation / n.sqrt()), n - 1.0)
    } else {
        let (a, b) = (call.numbers_in(0)?, call.numbers_in(1)?);
        if a.len() < 2 || b.len() < 2 {
            return Err(ErrorKind::Div0);
        }
        let (n, m) = (a.len() as f64, b.len() as f64);
        let gap = mean(&a) - mean(&b);
        if kind == 2 {
            let pooled = (squares(&a) + squares(&b)) / (n + m - 2.0);
            (gap / (pooled * (1.0 / n + 1.0 / m)).sqrt(), n + m - 2.0)
        } else {
            let (va, vb) = (squares(&a) / (n - 1.0) / n, squares(&b) / (m - 1.0) / m);
            let freedom = (va + vb).powi(2) / (va * va / (n - 1.0) + vb * vb / (m - 1.0));
            (gap / (va + vb).sqrt(), freedom)
        }
    };
    if !statistic.is_finite() || freedom <= 0.0 {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(
        dist::student_tail(statistic.abs(), freedom) * tails as f64,
    ))
}

fn z_test(call: Call2<'_, '_, '_>) -> Output {
    let numbers = call.numbers_in(0)?;
    let x = call.number(1)?;
    if numbers.is_empty() {
        return Err(ErrorKind::Na);
    }
    let n = numbers.len() as f64;
    let deviation = if call.is_missing(2) {
        (squares(&numbers) / (n - 1.0)).sqrt()
    } else {
        call.number(2)?
    };
    if deviation.is_nan() || deviation == 0.0 {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(
        1.0 - dist::normal_cdf((mean(&numbers) - x) / (deviation / n.sqrt())),
    ))
}
