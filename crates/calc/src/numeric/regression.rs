//! Множественная линейная регрессия методом наименьших квадратов.

/// Итог подгонки `y = m1*x1 + … + mk*xk + b`.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    /// Коэффициенты при столбцах в порядке столбцов.
    pub slopes: Vec<f64>,
    pub intercept: f64,
    pub slope_errors: Vec<f64>,
    pub intercept_error: f64,
    pub r_squared: f64,
    pub y_error: f64,
    pub fisher: f64,
    pub freedom: f64,
    pub regression: f64,
    pub residual: f64,
}

/// `columns` — независимые переменные. Столбец, линейно выражаемый через
/// предыдущие, получает нулевой коэффициент.
pub fn fit(columns: &[Vec<f64>], y: &[f64], with_intercept: bool) -> Option<Fit> {
    let rows = y.len();
    if rows == 0 || columns.iter().any(|column| column.len() != rows) {
        return None;
    }
    let count = columns.len();
    let mean = |values: &[f64]| super::sum(values.iter().copied()) / rows as f64;
    // Центрирование заменяет свободный член и сохраняет точность для дат.
    let centers: Vec<f64> = columns
        .iter()
        .map(|column| if with_intercept { mean(column) } else { 0.0 })
        .collect();
    let y_center = if with_intercept { mean(y) } else { 0.0 };
    let dot = |a: &[f64], b: &[f64]| super::sum(a.iter().zip(b).map(|(a, b)| a * b));
    let mut basis: Vec<Vec<f64>> = Vec::with_capacity(count);
    let mut upper = vec![vec![0.0; count]; count];
    let mut used = vec![true; count];
    for index in 0..count {
        let mut column: Vec<f64> = columns[index].iter().map(|x| x - centers[index]).collect();
        let original = dot(&column, &column).sqrt();
        // Повторная ортогонализация гасит погрешность первой.
        for _ in 0..2 {
            for (known, direction) in basis.iter().enumerate() {
                let projection = dot(direction, &column);
                upper[known][index] += projection;
                for (value, part) in column.iter_mut().zip(direction) {
                    *value -= projection * part;
                }
            }
        }
        let length = dot(&column, &column).sqrt();
        if length <= original * 1e-11 || length == 0.0 {
            used[index] = false;
            column.fill(0.0);
            upper[index][index] = 1.0;
        } else {
            upper[index][index] = length;
            column.iter_mut().for_each(|value| *value /= length);
        }
        basis.push(column);
    }
    let target: Vec<f64> = y.iter().map(|value| value - y_center).collect();
    let mut slopes: Vec<f64> = basis
        .iter()
        .map(|direction| dot(direction, &target))
        .collect();
    for index in (0..count).rev() {
        for next in index + 1..count {
            slopes[index] -= upper[index][next] * slopes[next];
        }
        slopes[index] = if used[index] {
            slopes[index] / upper[index][index]
        } else {
            0.0
        };
    }
    let intercept = y_center - dot(&slopes, &centers);
    let predicted = |row: usize| {
        intercept + super::sum((0..count).map(|index| slopes[index] * columns[index][row]))
    };
    let residual = super::sum((0..rows).map(|row| (y[row] - predicted(row)).powi(2)));
    let total = dot(&target, &target);
    let residual = if residual <= total * 1e-30 {
        0.0
    } else {
        residual
    };
    let regression = (total - residual).max(0.0);
    let active = used.iter().filter(|flag| **flag).count() as f64;
    let freedom = rows as f64 - active - f64::from(u8::from(with_intercept));
    let variance = if freedom > 0.0 {
        residual / freedom
    } else {
        0.0
    };
    // Обратная к R даёт ковариацию коэффициентов.
    let mut inverse = vec![vec![0.0; count]; count];
    for (column, &included) in used.iter().enumerate() {
        // Ковариация не использует столбцы исключённых переменных.
        if !included {
            continue;
        }
        for row in (0..=column).rev() {
            let unit = if row == column { 1.0 } else { 0.0 };
            let tail: f64 = (row + 1..=column)
                .map(|k| upper[row][k] * inverse[k][column])
                .sum();
            inverse[row][column] = (unit - tail) / upper[row][row];
        }
    }
    let covariance = |a: usize, b: usize| -> f64 {
        (0..count)
            .filter(|k| used[*k])
            .map(|k| inverse[a][k] * inverse[b][k])
            .sum()
    };
    let slope_errors = (0..count)
        .map(|index| {
            if used[index] {
                (variance * covariance(index, index)).sqrt()
            } else {
                0.0
            }
        })
        .collect();
    let spread: f64 = (0..count)
        .flat_map(|a| (0..count).map(move |b| (a, b)))
        .map(|(a, b)| centers[a] * centers[b] * covariance(a, b))
        .sum();
    let intercept_error = if with_intercept {
        (variance * (1.0 / rows as f64 + spread)).sqrt()
    } else {
        0.0
    };
    Some(Fit {
        slopes,
        intercept,
        slope_errors,
        intercept_error,
        r_squared: if total == 0.0 {
            1.0
        } else {
            regression / total
        },
        y_error: variance.sqrt(),
        fisher: if active > 0.0 {
            regression / active / variance
        } else {
            0.0
        },
        freedom,
        regression,
        residual,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluding_a_duplicate_preserves_standard_errors() {
        let a = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let b = vec![2.0, 1.0, 4.0, 3.0, 7.0];
        let y = [2.0, 7.0, 4.0, 10.0, 6.0];
        let plain = fit(&[a.clone(), b.clone()], &y, true).unwrap();
        let extra = fit(&[a.clone(), a, b], &y, true).unwrap();
        assert!(plain.intercept_error > 0.0);
        assert_eq!(extra.intercept_error, plain.intercept_error);
        assert_eq!(
            extra.slope_errors,
            [plain.slope_errors[0], 0.0, plain.slope_errors[1]]
        );
    }

    #[test]
    fn fits_plane_and_skips_collinear_column() {
        let x1 = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let x2 = vec![2.0, 1.0, 4.0, 3.0, 7.0];
        let y: Vec<f64> = x1
            .iter()
            .zip(&x2)
            .map(|(a, b)| 3.0 * a - 2.0 * b + 7.0)
            .collect();
        let exact = fit(&[x1.clone(), x2], &y, true).unwrap();
        assert!((exact.slopes[0] - 3.0).abs() < 1e-12);
        assert!((exact.slopes[1] + 2.0).abs() < 1e-12);
        assert!((exact.intercept - 7.0).abs() < 1e-11);
        let double = x1.iter().map(|x| x * 2.0).collect();
        let line: Vec<f64> = x1.iter().map(|x| 5.0 * x).collect();
        let reduced = fit(&[x1, double], &line, true).unwrap();
        assert_eq!(reduced.slopes[1], 0.0);
        assert_eq!(reduced.freedom, 3.0);
    }
}
