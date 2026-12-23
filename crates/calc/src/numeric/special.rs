//! Гамма, бета и функция ошибок.

use std::f64::consts::PI;

const LANCZOS_G: f64 = 607.0 / 128.0;
const LANCZOS: [f64; 15] = [
    0.999_999_999_999_997_1,
    57.156_235_665_862_92,
    -59.597_960_355_475_49,
    14.136_097_974_741_746,
    -0.491_913_816_097_620_2,
    3.399_464_998_481_189e-5,
    4.652_362_892_704_858e-5,
    -9.837_447_530_487_956e-5,
    1.580_887_032_249_125e-4,
    -2.102_644_417_241_049e-4,
    2.174_396_181_152_126_5e-4,
    -1.643_181_065_367_639e-4,
    8.441_822_398_385_275e-5,
    -2.619_083_840_158_141e-5,
    3.689_918_265_953_162_5e-6,
];

/// Логарифм гамма-функции для положительного аргумента.
pub fn ln_gamma(x: f64) -> f64 {
    if x.is_nan() || x <= 0.0 {
        return f64::NAN;
    }
    if x == 1.0 || x == 2.0 {
        return 0.0;
    }
    if x < 0.5 {
        return (PI / (PI * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let series = LANCZOS[1..]
        .iter()
        .enumerate()
        .fold(LANCZOS[0], |total, (index, value)| {
            total + value / (x + index as f64 + 1.0)
        });
    let base = x + LANCZOS_G + 0.5;
    0.5 * (2.0 * PI).ln() + (x + 0.5) * base.ln() - base + series.ln()
}

pub fn gamma(x: f64) -> f64 {
    if x.fract() == 0.0 {
        if x <= 0.0 {
            return f64::NAN;
        }
        if x <= 171.0 {
            return factorial(x as u32 - 1);
        }
    }
    if x < 0.5 {
        return PI / ((PI * x).sin() * gamma(1.0 - x));
    }
    ln_gamma(x).exp()
}

/// Точное произведение до 170!.
pub fn factorial(n: u32) -> f64 {
    (2..=n).fold(1.0, |total, value| total * f64::from(value))
}

pub fn ln_factorial(n: f64) -> f64 {
    if n < 171.0 {
        factorial(n as u32).ln()
    } else {
        ln_gamma(n + 1.0)
    }
}

/// Логарифм числа сочетаний.
pub fn ln_choose(n: f64, k: f64) -> f64 {
    ln_factorial(n) - ln_factorial(k) - ln_factorial(n - k)
}

/// Число сочетаний. Для небольших значений результат целый.
pub fn choose(n: f64, k: f64) -> f64 {
    let k = k.min(n - k);
    if k < 0.0 {
        return 0.0;
    }
    if k > 1000.0 {
        return ln_choose(n, k).exp();
    }
    let mut total = 1.0;
    for step in 1..=k as u64 {
        let step = step as f64;
        total = total * (n - k + step) / step;
        if total < 1e15 {
            total = total.round();
        }
    }
    total
}

/// Регуляризованные неполные гамма-функции: нижняя `P` и верхняя `Q`.
pub fn incomplete_gamma(a: f64, x: f64) -> (f64, f64) {
    if a.is_nan() || x.is_nan() || a <= 0.0 || x < 0.0 {
        return (f64::NAN, f64::NAN);
    }
    if x == 0.0 {
        return (0.0, 1.0);
    }
    if x.is_infinite() {
        return (1.0, 0.0);
    }
    let front = (a * x.ln() - x - ln_gamma(a)).exp();
    if x < a + 1.0 {
        let mut term = 1.0 / a;
        let mut total = term;
        let mut n = a;
        for _ in 0..100_000 {
            n += 1.0;
            term *= x / n;
            total += term;
            if term.abs() < total.abs() * 1e-17 {
                break;
            }
        }
        let lower = (total * front).clamp(0.0, 1.0);
        (lower, 1.0 - lower)
    } else {
        // Непрерывная дробь методом Ленца.
        let tiny = 1e-300;
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / tiny;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..100_000 {
            let i = f64::from(i);
            let an = -i * (i - a);
            b += 2.0;
            d = an * d + b;
            if d.abs() < tiny {
                d = tiny;
            }
            c = b + an / c;
            if c.abs() < tiny {
                c = tiny;
            }
            d = 1.0 / d;
            let delta = d * c;
            h *= delta;
            if (delta - 1.0).abs() < 1e-16 {
                break;
            }
        }
        let upper = (front * h).clamp(0.0, 1.0);
        (1.0 - upper, upper)
    }
}

pub fn erf(x: f64) -> f64 {
    let (lower, _) = incomplete_gamma(0.5, x * x);
    lower.copysign(x)
}

pub fn erfc(x: f64) -> f64 {
    let (lower, upper) = incomplete_gamma(0.5, x * x);
    if x >= 0.0 { upper } else { 1.0 + lower }
}

/// Регуляризованная неполная бета-функция `I_x(a, b)`.
pub fn incomplete_beta(x: f64, a: f64, b: f64) -> f64 {
    if x.is_nan() || a <= 0.0 || b <= 0.0 || !(0.0..=1.0).contains(&x) {
        return f64::NAN;
    }
    if x == 0.0 || x == 1.0 {
        return x;
    }
    let front = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (-x).ln_1p()).exp();
    let value = if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_fraction(x, a, b) / a
    } else {
        1.0 - front * beta_fraction(1.0 - x, b, a) / b
    };
    value.clamp(0.0, 1.0)
}

fn beta_fraction(x: f64, a: f64, b: f64) -> f64 {
    let tiny = 1e-300;
    let guard = |value: f64| if value.abs() < tiny { tiny } else { value };
    let mut c = 1.0;
    let mut d = 1.0 / guard(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    for m in 1..100_000 {
        let m = f64::from(m);
        let even = m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m));
        d = 1.0 / guard(1.0 + even * d);
        c = guard(1.0 + even / c);
        h *= d * c;
        let odd = -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0));
        d = 1.0 / guard(1.0 + odd * d);
        c = guard(1.0 + odd / c);
        let delta = d * c;
        h *= delta;
        if (delta - 1.0).abs() < 1e-16 {
            break;
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= b.abs() * 1e-12 + 1e-300, "{a} != {b}");
    }

    #[test]
    fn known_values() {
        close(ln_gamma(0.5), PI.sqrt().ln());
        close(gamma(2.5), 1.329_340_388_179_137);
        close(gamma(-3.75), 0.267_866_128_861_417);
        close(erf(1.0), 0.842_700_792_949_714_9);
        close(erf(0.745), 0.707_928_920_095_737_5);
        close(erfc(3.0), 2.209_049_699_858_544e-5);
        close(erfc(-0.5), 1.520_499_877_813_046_5);
        close(incomplete_beta(0.5, 2.0, 3.0), 0.6875);
        close(incomplete_gamma(3.0, 2.0).0, 0.323_323_583_816_936_5);
        assert_eq!(choose(52.0, 5.0), 2_598_960.0);
        assert_eq!(choose(8.0, 2.0), 28.0);
    }
}
