//! Функции Бесселя целого порядка так, как их считает Excel.
//!
//! Excel берёт приближения Абрамовица и Стиган (9.4, 9.8) и рациональные
//! приближения Харта для порядков 0 и 1, а остальные порядки получает
//! рекуррентно. В BESSELJ для |x| ≥ 8 Excel повторяет один коэффициент,
//! поэтому для этой формулы есть отдельный вариант приближения.
//! Точные интегралы остались в тестах и ограничивают погрешность.

/// Запас порядков для рекурсии вниз.
const DEPTH: f64 = 40.0;
/// Значение, после которого промежуточный ряд уменьшается.
const LARGE: f64 = 1e10;
/// 2/π с точностью исходных таблиц.
#[expect(
    clippy::approx_constant,
    reason = "точное 2/π изменило бы последние цифры ответа Excel"
)]
const TWO_OVER_PI: f64 = 0.636_619_772;

/// Многочлен по схеме Горнера, младшие степени первыми.
fn poly(x: f64, factors: &[f64]) -> f64 {
    factors
        .iter()
        .rev()
        .fold(0.0, |sum, factor| factor + x * sum)
}

/// Амплитуды P и Q для |x| ≥ 8 и фаза.
fn wave0(x: f64, excel_j: bool) -> (f64, f64, f64, f64) {
    let z = 8.0 / x;
    let y = z * z;
    let p = poly(
        y,
        &[
            1.0,
            if excel_j {
                -0.109_862_826_7e-2
            } else {
                -0.109_862_862_7e-2
            },
            0.273_451_040_7e-4,
            -0.207_337_063_9e-5,
            0.209_388_721_1e-6,
        ],
    );
    let q = poly(
        y,
        &[
            -0.156_249_999_5e-1,
            0.143_048_876_5e-3,
            -0.691_114_765_1e-5,
            0.762_109_516_1e-6,
            -0.934_935_152e-7,
        ],
    );
    (p, q, z, x - 0.785_398_164)
}

fn wave1(x: f64, excel_j: bool) -> (f64, f64, f64, f64) {
    let z = 8.0 / x;
    let y = z * z;
    // Восстановлено по значениям Excel для Mac. Только у BESSELJ
    // коэффициент при y² повторяется при y³, сдвигая старшие степени.
    let c = -0.351_639_649_6e-4;
    let tail = 0.245_752_017_4e-5 - y * 0.240_337_019e-6;
    let tail = if excel_j { c + y * tail } else { tail };
    let p = 1.0 + y * (0.183_105e-2 + y * (c + y * tail));
    let q = poly(
        y,
        &[
            0.046_874_999_95,
            -0.200_269_087_3e-3,
            0.844_919_909_6e-5,
            -0.882_289_87e-6,
            0.105_787_412e-6,
        ],
    );
    (p, q, z, x - 2.356_194_491)
}

fn j0(x: f64, excel_j: bool) -> f64 {
    let x = x.abs();
    if x < 8.0 {
        let y = x * x;
        return poly(
            y,
            &[
                57_568_490_574.0,
                -13_362_590_354.0,
                651_619_640.7,
                -11_214_424.18,
                77_392.330_17,
                -184.905_245_6,
            ],
        ) / poly(
            y,
            &[
                57_568_490_411.0,
                1_029_532_985.0,
                9_494_680.718,
                59_272.648_53,
                267.853_271_2,
                1.0,
            ],
        );
    }
    let (p, q, z, phase) = wave0(x, excel_j);
    (TWO_OVER_PI / x).sqrt() * (phase.cos() * p - z * phase.sin() * q)
}

fn j1(x: f64, excel_j: bool) -> f64 {
    let size = x.abs();
    if size < 8.0 {
        let y = x * x;
        return x * poly(
            y,
            &[
                72_362_614_232.0,
                -7_895_059_235.0,
                242_396_853.1,
                -2_972_611.439,
                15_704.482_60,
                -30.160_366_06,
            ],
        ) / poly(
            y,
            &[
                144_725_228_442.0,
                2_300_535_178.0,
                18_583_304.74,
                99_447.433_94,
                376.999_139_7,
                1.0,
            ],
        );
    }
    let (p, q, z, phase) = wave1(size, excel_j);
    let value = (TWO_OVER_PI / size).sqrt() * (phase.cos() * p - z * phase.sin() * q);
    if x < 0.0 { -value } else { value }
}

fn y0(x: f64) -> f64 {
    if x < 8.0 {
        let y = x * x;
        return poly(
            y,
            &[
                -2_957_821_389.0,
                7_062_834_065.0,
                -512_359_803.6,
                10_879_881.29,
                -86_327.927_57,
                228.462_273_3,
            ],
        ) / poly(
            y,
            &[
                40_076_544_269.0,
                745_249_964.8,
                7_189_466.438,
                47_447.264_70,
                226.103_024_4,
                1.0,
            ],
        ) + TWO_OVER_PI * j0(x, false) * x.ln();
    }
    let (p, q, z, phase) = wave0(x, false);
    (TWO_OVER_PI / x).sqrt() * (phase.sin() * p + z * phase.cos() * q)
}

fn y1(x: f64) -> f64 {
    if x < 8.0 {
        let y = x * x;
        return x * poly(
            y,
            &[
                -0.490_060_494_3e13,
                0.127_527_439_0e13,
                -0.515_343_813_9e11,
                0.734_926_455_1e9,
                -0.423_792_272_6e7,
                0.851_193_793_5e4,
            ],
        ) / poly(
            y,
            &[
                0.249_958_057_0e14,
                0.424_441_966_4e12,
                0.373_365_036_7e10,
                0.224_590_400_2e8,
                0.102_042_605_0e6,
                0.354_963_288_5e3,
                1.0,
            ],
        ) + TWO_OVER_PI * (j1(x, false) * x.ln() - 1.0 / x);
    }
    let (p, q, z, phase) = wave1(x, false);
    (TWO_OVER_PI / x).sqrt() * (phase.sin() * p + z * phase.cos() * q)
}

fn i0(x: f64) -> f64 {
    let x = x.abs();
    if x < 3.75 {
        let y = (x / 3.75).powi(2);
        return poly(
            y,
            &[
                1.0,
                3.515_622_9,
                3.089_942_4,
                1.206_749_2,
                0.265_973_2,
                0.360_768e-1,
                0.458_13e-2,
            ],
        );
    }
    x.exp() / x.sqrt()
        * poly(
            3.75 / x,
            &[
                0.398_942_28,
                0.132_859_2e-1,
                0.225_319e-2,
                -0.157_565e-2,
                0.916_281e-2,
                -0.205_770_6e-1,
                0.263_553_7e-1,
                -0.164_763_3e-1,
                0.392_377e-2,
            ],
        )
}

fn i1(x: f64) -> f64 {
    let size = x.abs();
    let value = if size < 3.75 {
        let y = (x / 3.75).powi(2);
        size * poly(
            y,
            &[
                0.5,
                0.878_905_94,
                0.514_988_69,
                0.150_849_34,
                0.265_873_3e-1,
                0.301_532e-2,
                0.324_11e-3,
            ],
        )
    } else {
        size.exp() / size.sqrt()
            * poly(
                3.75 / size,
                &[
                    0.398_942_28,
                    -0.398_802_4e-1,
                    -0.362_018e-2,
                    0.163_801e-2,
                    -0.103_155_5e-1,
                    0.228_296_7e-1,
                    -0.289_531_2e-1,
                    0.178_765_4e-1,
                    -0.420_059e-2,
                ],
            )
    };
    if x < 0.0 { -value } else { value }
}

fn k0(x: f64) -> f64 {
    if x <= 2.0 {
        return -(x / 2.0).ln() * i0(x)
            + poly(
                x * x / 4.0,
                &[
                    -0.577_215_66,
                    0.422_784_20,
                    0.230_697_56,
                    0.348_859_0e-1,
                    0.262_698e-2,
                    0.107_50e-3,
                    0.74e-5,
                ],
            );
    }
    (-x).exp() / x.sqrt()
        * poly(
            2.0 / x,
            &[
                1.253_314_14,
                -0.783_235_8e-1,
                0.218_956_8e-1,
                -0.106_244_6e-1,
                0.587_872e-2,
                -0.251_540e-2,
                0.532_08e-3,
            ],
        )
}

fn k1(x: f64) -> f64 {
    if x <= 2.0 {
        return (x / 2.0).ln() * i1(x)
            + 1.0 / x
                * poly(
                    x * x / 4.0,
                    &[
                        1.0,
                        0.154_431_44,
                        -0.672_785_79,
                        -0.181_568_97,
                        -0.191_940_2e-1,
                        -0.110_404e-2,
                        -0.468_6e-4,
                    ],
                );
    }
    (-x).exp() / x.sqrt()
        * poly(
            2.0 / x,
            &[
                1.253_314_14,
                0.234_986_19,
                -0.365_562_0e-1,
                0.150_426_8e-1,
                -0.780_353e-2,
                0.325_614e-2,
                -0.682_45e-3,
            ],
        )
}

/// Значение порядка `n` из порядков 0 и 1: `next = k·(2/x)·now + sign·before`.
fn climb(n: f64, x: f64, zero: f64, one: f64, sign: f64) -> f64 {
    if n < 1.0 {
        return zero;
    }
    let (mut before, mut now) = (zero, one);
    for order in 1..n as u32 {
        let next = f64::from(order) * (2.0 / x) * now + sign * before;
        (before, now) = (now, next);
    }
    now
}

fn start(n: f64) -> u32 {
    2 * ((n as u32 + (DEPTH * n).sqrt() as u32) / 2)
}

pub fn j(n: f64, x: f64) -> f64 {
    first_kind(n, x, false)
}

/// Вариант BESSELJ с амплитудой Excel при |x| ≥ 8.
pub fn excel_j(n: f64, x: f64) -> f64 {
    first_kind(n, x, true)
}

fn first_kind(n: f64, x: f64, excel_j: bool) -> f64 {
    if n < 1.0 {
        return j0(x, excel_j);
    }
    if n < 2.0 {
        return j1(x, excel_j);
    }
    let size = x.abs();
    if size == 0.0 {
        return 0.0;
    }
    let value = if size > n {
        climb(n, size, j0(size, excel_j), j1(size, excel_j), -1.0)
    } else {
        // Вверх рекурсия здесь неустойчива. Идём вниз и нормируем по сумме
        // чётных порядков.
        let (mut above, mut now, mut sum, mut found) = (0.0, 1.0, 0.0, 0.0);
        let mut is_counted = false;
        for order in (1..=start(n)).rev() {
            let below = f64::from(order) * (2.0 / size) * now - above;
            (above, now) = (now, below);
            if f64::abs(now) > LARGE {
                now /= LARGE;
                above /= LARGE;
                found /= LARGE;
                sum /= LARGE;
            }
            if is_counted {
                sum += now;
            }
            is_counted = !is_counted;
            if f64::from(order) == n {
                found = above;
            }
        }
        found / (2.0 * sum - now)
    };
    if x < 0.0 && n % 2.0 != 0.0 {
        -value
    } else {
        value
    }
}

pub fn i(n: f64, x: f64) -> f64 {
    if n < 1.0 {
        return i0(x);
    }
    if n < 2.0 {
        return i1(x);
    }
    if x == 0.0 {
        return 0.0;
    }
    let (mut above, mut now, mut found) = (0.0, 1.0, 0.0);
    for order in (1..=2 * (n as u32 + (DEPTH * n).sqrt() as u32)).rev() {
        let below = above + f64::from(order) * (2.0 / x.abs()) * now;
        (above, now) = (now, below);
        if f64::abs(now) > LARGE {
            found /= LARGE;
            now /= LARGE;
            above /= LARGE;
        }
        if f64::from(order) == n {
            found = above;
        }
    }
    let value = found * (i0(x) / now);
    if x < 0.0 && n % 2.0 != 0.0 {
        -value
    } else {
        value
    }
}

pub fn k(n: f64, x: f64) -> f64 {
    climb(n, x, k0(x), k1(x), 1.0)
}

pub fn y(n: f64, x: f64) -> f64 {
    climb(n, x, y0(x), y1(x), -1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Точные значения через интегральные представления.
    mod exact {
        use std::f64::consts::PI;

        /// Правило трапеций для периодической функции сходится экспоненциально.
        fn periodic(points: usize, function: impl Fn(f64) -> f64) -> f64 {
            let step = PI / points as f64;
            let ends = 0.5 * (function(0.0) + function(PI));
            let inner = crate::numeric::sum((1..points).map(|index| function(index as f64 * step)));
            (ends + inner) / points as f64
        }

        fn points(n: f64, x: f64) -> usize {
            (n + x.abs()) as usize * 2 + 64
        }

        pub fn j(n: f64, x: f64) -> f64 {
            periodic(points(n, x), |t| (n * t - x * t.sin()).cos())
        }

        pub fn i(n: f64, x: f64) -> f64 {
            periodic(points(n, x), |t| (x * t.cos()).exp() * (n * t).cos())
        }

        /// Интеграл на луче от быстро убывающей функции методом двойной экспоненты.
        fn ray(function: impl Fn(f64) -> f64) -> f64 {
            let step = 1.0 / 64.0;
            crate::numeric::sum((-320..=320).map(|index| {
                let s = f64::from(index) * step;
                let t = (PI / 2.0 * s.sinh()).exp();
                let weight = t * PI / 2.0 * s.cosh();
                let value = function(t) * weight;
                if value.is_finite() { value } else { 0.0 }
            })) * step
        }

        /// Интеграл на конечном отрезке методом двойной экспоненты.
        fn segment(low: f64, high: f64, function: impl Fn(f64) -> f64) -> f64 {
            let step = 1.0 / 128.0;
            let (middle, half) = (f64::midpoint(low, high), (high - low) / 2.0);
            crate::numeric::sum((-512..=512).map(|index| {
                let s = f64::from(index) * step;
                let inner = PI / 2.0 * s.sinh();
                let weight = PI / 2.0 * s.cosh() / inner.cosh().powi(2);
                let value = function(middle + half * inner.tanh()) * weight;
                if value.is_finite() { value } else { 0.0 }
            })) * step
                * half
        }

        pub fn k(n: f64, x: f64) -> f64 {
            ray(|t| (-x * t.cosh() + n * t).exp() * 0.5 * (1.0 + (-2.0 * n * t).exp()))
        }

        pub fn y(n: f64, x: f64) -> f64 {
            let sign = if n % 2.0 == 0.0 { 1.0 } else { -1.0 };
            let wave = segment(0.0, PI, |t| (x * t.sin() - n * t).sin());
            let decay = ray(|t| {
                let fall = -x * t.sinh();
                (fall + n * t).exp() + sign * (fall - n * t).exp()
            });
            (wave - decay) / PI
        }
    }

    /// Ответы Excel 16.118 для Mac из сверки 20 декабря 2026 года.
    #[test]
    fn excel_digits_are_repeated() {
        for (value, excel) in [
            (i(1.0, 1.5), 0.981_666_428_475_166),
            (j(2.0, 1.9), 0.329_925_828_669_785_2),
            (k(1.0, 1.5), 0.277_387_803_632_258_7),
            (y(1.0, 2.5), 0.145_918_137_508_312_84),
        ] {
            assert!((value - excel).abs() <= 2e-16, "{value} != {excel}");
        }
    }

    #[test]
    fn excel_j_uses_a_different_amplitude_from_y() {
        for (n, x, excel) in [
            (0.0, 8.0, 0.171_650_807_317_693_55),
            (1.0, 8.0, 0.234_628_386_507_074_4),
            (1.0, -12.0, 0.223_446_384_622_819_52),
            (2.0, 8.0, -0.112_993_710_690_924_95),
            (4.0, 9.27, -0.274_361_956_426_170_84),
        ] {
            let actual = excel_j(n, x);
            assert!(
                (actual - excel).abs() <= 1e-15,
                "J{n}({x}) = {actual}, Excel {excel}"
            );
        }
        assert!((y(1.0, 8.0) + 0.158_060_461_835_146_2).abs() <= 1e-15);
    }

    /// Опечатка в коэффициенте вывела бы погрешность за пределы таблиц.
    #[test]
    fn approximations_stay_close_to_the_integrals() {
        for order in 0..6 {
            let n = f64::from(order);
            for step in 1..60 {
                let x = f64::from(step) * 0.37;
                let scale = (std::f64::consts::FRAC_2_PI / x).sqrt().max(1e-3);
                let wave = (j(n, x) - exact::j(n, x)).abs() / scale;
                assert!(wave < 4e-7, "J{n}({x}): {wave}");
                for (name, value, sample) in [
                    ("I", i(n, x), exact::i(n, x)),
                    ("K", k(n, x), exact::k(n, x)),
                ] {
                    let error = (value / sample - 1.0).abs();
                    assert!(error < 2e-6, "{name}{n}({x}): {error}");
                }
                let sample = exact::y(n, x);
                let error = (y(n, x) - sample).abs() / sample.abs().max(scale);
                assert!(error < 2e-6, "Y{n}({x}): {error}");
            }
        }
    }

    #[test]
    fn signs_and_zero_follow_the_order() {
        assert!((j(3.0, -2.0) + j(3.0, 2.0)).abs() < 1e-15);
        assert!((i(2.0, -2.0) - i(2.0, 2.0)).abs() < 1e-15);
        assert_eq!((j(4.0, 0.0), i(4.0, 0.0)), (0.0, 0.0));
    }
}
