//! Плотности, функции распределения и обратные к ним.

use std::f64::consts::{PI, SQRT_2};

use super::solve::invert;
use super::special::{erfc, incomplete_beta, incomplete_gamma, ln_choose, ln_factorial, ln_gamma};

pub fn normal_pdf(z: f64) -> f64 {
    (-0.5 * z * z).exp() / (2.0 * PI).sqrt()
}

pub fn normal_cdf(z: f64) -> f64 {
    0.5 * erfc(-z / SQRT_2)
}

/// Обратное нормальное распределение: приближение Экклама с уточнением.
pub fn normal_inv(p: f64) -> f64 {
    if p == 0.5 {
        return 0.0;
    }
    if p > 0.5 {
        return -normal_inv(1.0 - p);
    }
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    let poly = |coefficients: &[f64], x: f64| coefficients.iter().fold(0.0, |t, c| t * x + c);
    let mut x = if p < 0.02425 {
        let q = (-2.0 * p.ln()).sqrt();
        poly(&C, q) / (poly(&D, q) * q + 1.0)
    } else {
        let q = p - 0.5;
        let r = q * q;
        poly(&A, r) * q / (poly(&B, r) * r + 1.0)
    };
    for _ in 0..3 {
        // Метод Галлея удваивает и утраивает число верных цифр.
        let error = normal_cdf(x) - p;
        let step = error * (2.0 * PI).sqrt() * (0.5 * x * x).exp();
        x -= step / (1.0 + x * step / 2.0);
    }
    x
}

pub fn gamma_pdf(x: f64, shape: f64, scale: f64) -> f64 {
    if x < 0.0 {
        return 0.0;
    }
    if x == 0.0 {
        return match shape.partial_cmp(&1.0) {
            Some(std::cmp::Ordering::Equal) => 1.0 / scale,
            Some(std::cmp::Ordering::Greater) => 0.0,
            _ => f64::INFINITY,
        };
    }
    ((shape - 1.0) * x.ln() - x / scale - ln_gamma(shape) - shape * scale.ln()).exp()
}

pub fn gamma_cdf(x: f64, shape: f64, scale: f64) -> f64 {
    incomplete_gamma(shape, (x / scale).max(0.0)).0
}

pub fn gamma_inv(p: f64, shape: f64, scale: f64) -> f64 {
    if p == 0.0 {
        return 0.0;
    }
    scale * invert(|x| incomplete_gamma(shape, x).0, p, 0.0, shape.max(1.0))
}

pub fn chi_squared_tail(x: f64, freedom: f64) -> f64 {
    incomplete_gamma(freedom / 2.0, (x / 2.0).max(0.0)).1
}

pub fn chi_squared_tail_inv(p: f64, freedom: f64) -> f64 {
    if p >= 1.0 {
        return 0.0;
    }
    2.0 * invert(
        |x| -incomplete_gamma(freedom / 2.0, x).1,
        -p,
        0.0,
        freedom.max(1.0),
    )
}

pub fn beta_cdf(x: f64, a: f64, b: f64) -> f64 {
    incomplete_beta(x, a, b)
}

pub fn beta_pdf(x: f64, a: f64, b: f64) -> f64 {
    let front = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b);
    (front + (a - 1.0) * x.ln() + (b - 1.0) * (-x).ln_1p()).exp()
}

pub fn beta_inv(p: f64, a: f64, b: f64) -> f64 {
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..1100 {
        let middle = f64::midpoint(low, high);
        if middle == low || middle == high {
            break;
        }
        if incomplete_beta(middle, a, b) < p {
            low = middle;
        } else {
            high = middle;
        }
    }
    f64::midpoint(low, high)
}

/// Вероятность справа для распределения Стьюдента при `t >= 0`.
pub fn student_tail(t: f64, freedom: f64) -> f64 {
    0.5 * incomplete_beta(freedom / (freedom + t * t), freedom / 2.0, 0.5)
}

pub fn student_cdf(t: f64, freedom: f64) -> f64 {
    if t >= 0.0 {
        1.0 - student_tail(t, freedom)
    } else {
        student_tail(t, freedom)
    }
}

pub fn student_pdf(t: f64, freedom: f64) -> f64 {
    let front = ln_gamma((freedom + 1.0) / 2.0) - ln_gamma(freedom / 2.0);
    (front - 0.5 * (freedom * PI).ln() - (freedom + 1.0) / 2.0 * (t * t / freedom).ln_1p()).exp()
}

/// Значение `t`, справа от которого лежит вероятность `p <= 0.5`.
pub fn student_tail_inv(p: f64, freedom: f64) -> f64 {
    if p == 0.5 {
        return 0.0;
    }
    invert(|t| -student_tail(t, freedom), -p, 0.0, 2.0)
}

pub fn student_inv(p: f64, freedom: f64) -> f64 {
    if p >= 0.5 {
        student_tail_inv(1.0 - p, freedom)
    } else {
        -student_tail_inv(p, freedom)
    }
}

pub fn fisher_cdf(x: f64, d1: f64, d2: f64) -> f64 {
    incomplete_beta(d1 * x / (d1 * x + d2), d1 / 2.0, d2 / 2.0)
}

pub fn fisher_tail(x: f64, d1: f64, d2: f64) -> f64 {
    incomplete_beta(d2 / (d1 * x + d2), d2 / 2.0, d1 / 2.0)
}

pub fn fisher_pdf(x: f64, d1: f64, d2: f64) -> f64 {
    if x == 0.0 {
        return match d1.partial_cmp(&2.0) {
            Some(std::cmp::Ordering::Equal) => 1.0,
            Some(std::cmp::Ordering::Greater) => 0.0,
            _ => f64::INFINITY,
        };
    }
    let front = ln_gamma((d1 + d2) / 2.0) - ln_gamma(d1 / 2.0) - ln_gamma(d2 / 2.0);
    (front + d1 / 2.0 * (d1 / d2).ln() + (d1 / 2.0 - 1.0) * x.ln()
        - (d1 + d2) / 2.0 * (d1 * x / d2).ln_1p())
    .exp()
}

pub fn fisher_inv(p: f64, d1: f64, d2: f64) -> f64 {
    if p == 0.0 {
        return 0.0;
    }
    invert(|x| fisher_cdf(x, d1, d2), p, 0.0, 1.0)
}

pub fn fisher_tail_inv(p: f64, d1: f64, d2: f64) -> f64 {
    if p >= 1.0 {
        return 0.0;
    }
    invert(|x| -fisher_tail(x, d1, d2), -p, 0.0, 1.0)
}

pub fn binomial_pmf(k: f64, n: f64, p: f64) -> f64 {
    if p == 0.0 {
        return f64::from(u8::from(k == 0.0));
    }
    if p == 1.0 {
        return f64::from(u8::from(k == n));
    }
    (ln_choose(n, k) + k * p.ln() + (n - k) * (-p).ln_1p()).exp()
}

pub fn binomial_cdf(k: f64, n: f64, p: f64) -> f64 {
    if k >= n {
        return 1.0;
    }
    if k < 0.0 {
        return 0.0;
    }
    if n <= 1000.0 {
        return super::sum((0..=k as u64).map(|i| binomial_pmf(i as f64, n, p))).min(1.0);
    }
    incomplete_beta(1.0 - p, n - k, k + 1.0)
}

/// Наименьшее `k`, при котором накопленная вероятность не меньше `alpha`.
pub fn binomial_inv(n: f64, p: f64, alpha: f64) -> f64 {
    let (mut low, mut high) = (0.0f64, n);
    while low < high {
        let middle = f64::midpoint(low, high).floor();
        if binomial_cdf(middle, n, p) >= alpha {
            high = middle;
        } else {
            low = middle + 1.0;
        }
    }
    low
}

pub fn negative_binomial_pmf(failures: f64, successes: f64, p: f64) -> f64 {
    if p == 1.0 {
        return f64::from(u8::from(failures == 0.0));
    }
    (ln_choose(failures + successes - 1.0, successes - 1.0)
        + successes * p.ln()
        + failures * (-p).ln_1p())
    .exp()
}

pub fn negative_binomial_cdf(failures: f64, successes: f64, p: f64) -> f64 {
    incomplete_beta(p, successes, failures + 1.0)
}

pub fn hypergeometric_pmf(k: f64, draws: f64, successes: f64, population: f64) -> f64 {
    if k < 0.0 || k > draws || k > successes || draws - k > population - successes {
        return 0.0;
    }
    (ln_choose(successes, k) + ln_choose(population - successes, draws - k)
        - ln_choose(population, draws))
    .exp()
}

pub fn poisson_pmf(k: f64, mean: f64) -> f64 {
    if mean == 0.0 {
        return f64::from(u8::from(k == 0.0));
    }
    (k * mean.ln() - mean - ln_factorial(k)).exp()
}

pub fn poisson_cdf(k: f64, mean: f64) -> f64 {
    if mean == 0.0 {
        return 1.0;
    }
    incomplete_gamma(k + 1.0, mean).1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= b.abs() * 1e-10 + 1e-14, "{a} != {b}");
    }

    #[test]
    fn inverses_return_to_probability() {
        for p in [1e-12, 1e-4, 0.025, 0.3, 0.5, 0.7, 0.975, 0.9999] {
            close(normal_cdf(normal_inv(p)), p);
            close(gamma_cdf(gamma_inv(p, 2.3, 1.7), 2.3, 1.7), p);
            close(chi_squared_tail(chi_squared_tail_inv(p, 7.0), 7.0), p);
            close(beta_cdf(beta_inv(p, 2.5, 4.0), 2.5, 4.0), p);
            close(student_cdf(student_inv(p, 9.0), 9.0), p);
            close(fisher_cdf(fisher_inv(p, 4.0, 11.0), 4.0, 11.0), p);
            close(fisher_tail(fisher_tail_inv(p, 4.0, 11.0), 4.0, 11.0), p);
        }
    }

    #[test]
    fn known_values() {
        close(normal_inv(0.975), 1.959_963_984_540_054);
        close(normal_cdf(1.333_333), 0.908_788_725_604_095);
        close(
            student_tail(1.959_999_998, 60.0) * 2.0,
            0.054_644_929_975_921,
        );
        close(chi_squared_tail(18.307, 10.0), 0.050_000_589_091_398);
        assert!((fisher_tail(15.206_864_87, 6.0, 4.0) - 0.01).abs() < 1e-9);
        close(binomial_pmf(6.0, 10.0, 0.5), 0.205_078_125);
        close(
            hypergeometric_pmf(1.0, 4.0, 8.0, 20.0),
            0.363_261_093_911_249,
        );
        close(poisson_cdf(2.0, 5.0), 0.124_652_019_483_081);
    }
}
