//! Поиск корней.

/// Ньютон с численной производной. Применяется там, где Excel тоже уточняет
/// корень от начального приближения.
pub fn newton(
    function: impl Fn(f64) -> f64,
    guess: f64,
    valid: impl Fn(f64) -> bool,
) -> Option<f64> {
    let mut x = guess;
    for _ in 0..200 {
        let y = function(x);
        if !y.is_finite() {
            return None;
        }
        if y == 0.0 {
            return Some(x);
        }
        let step = (x.abs() * 1e-7).max(1e-9);
        let slope = (function(x + step) - function(x - step)) / (2.0 * step);
        if slope == 0.0 || !slope.is_finite() {
            return None;
        }
        let mut next = x - y / slope;
        let mut halvings = 0;
        while !valid(next) && halvings < 60 {
            next = f64::midpoint(x, next);
            halvings += 1;
        }
        if (next - x).abs() <= 1e-13 * next.abs().max(1e-3) {
            return Some(next);
        }
        x = next;
    }
    None
}

/// Деление отрезка для монотонной или меняющей знак функции.
pub fn bisect(function: impl Fn(f64) -> f64, mut low: f64, mut high: f64) -> Option<f64> {
    let mut at_low = function(low);
    let at_high = function(high);
    if at_low == 0.0 {
        return Some(low);
    }
    if at_high == 0.0 {
        return Some(high);
    }
    if at_low.signum() == at_high.signum() || at_low.is_nan() || at_high.is_nan() {
        return None;
    }
    for _ in 0..2000 {
        let middle = f64::midpoint(low, high);
        if middle == low || middle == high {
            break;
        }
        let value = function(middle);
        if value == 0.0 {
            return Some(middle);
        }
        if value.signum() == at_low.signum() {
            low = middle;
            at_low = value;
        } else {
            high = middle;
        }
    }
    Some(f64::midpoint(low, high))
}

/// Ищет смену знака по сетке и уточняет корень, ближайший к приближению.
pub fn scan(function: impl Fn(f64) -> f64, grid: &[f64], guess: f64) -> Option<f64> {
    let values: Vec<f64> = grid.iter().map(|x| function(*x)).collect();
    grid.windows(2)
        .zip(values.windows(2))
        .filter(|(_, y)| y[0].is_finite() && y[1].is_finite() && y[0].signum() != y[1].signum())
        .filter_map(|(x, _)| bisect(&function, x[0], x[1]))
        .min_by(|a, b| (a - guess).abs().total_cmp(&(b - guess).abs()))
}

/// Обращает возрастающую функцию распределения на луче или прямой.
pub fn invert(cdf: impl Fn(f64) -> f64, p: f64, mut low: f64, mut high: f64) -> f64 {
    // Расширяем границы, пока они не охватят вероятность.
    for _ in 0..1100 {
        if cdf(high) >= p {
            break;
        }
        low = high;
        high = if high <= 0.0 { 1.0 } else { high * 2.0 };
    }
    for _ in 0..1100 {
        if cdf(low) <= p {
            break;
        }
        high = low;
        low = if low >= 0.0 { -1.0 } else { low * 2.0 };
    }
    for _ in 0..2000 {
        let middle = f64::midpoint(low, high);
        if middle == low || middle == high {
            break;
        }
        if cdf(middle) < p {
            low = middle;
        } else {
            high = middle;
        }
    }
    f64::midpoint(low, high)
}
