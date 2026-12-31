//! Точные двоичные входы без округления при чтении текстовых констант.
use ro_calc::{Book, Cell, CellKey, Value, ValueSource};
use ro_i18n::Language;

fn check(x: &[f64], y: &[f64], cases: &[(&str, f64)]) {
    let mut book = Book::new();
    book.environment.language = Language::English;
    let sheet = book.add_sheet("Data").unwrap();
    let key = |i, col| CellKey::new(sheet, Cell::new(i as u32, col));
    for (col, values) in [(0, x), (1, y)] {
        for (i, &v) in values.iter().enumerate() {
            book.set_value(key(i, col), Value::Number(v)).unwrap();
        }
    }
    for (i, &(formula, _)) in cases.iter().enumerate() {
        book.enter_formula(key(i, 2), formula).unwrap();
    }
    book.calculate_all();
    for (i, &(formula, expected)) in cases.iter().enumerate() {
        let view = book.view(key(i, 2));
        assert_eq!(view.source, ValueSource::Computed);
        let Value::Number(actual) = view.value else {
            panic!("{formula}: {:?}", view.value);
        };
        assert!(
            (actual - expected).abs() <= 2e-14 * expected.abs(),
            "{formula}: {actual:e} вместо {expected:e}"
        );
    }
}

#[test]
fn finite_statistics_when_squares_overflow_or_underflow() {
    for exponent in [600, -600, 300, -300, 0] {
        let s = 2f64.powi(exponent);
        check(
            &[-s, 0., s],
            &[2. * s, 0., -2. * s],
            &[
                ("=CORREL(A1:A3,B1:B3)", -1.),
                ("=PEARSON(A1:A3,B1:B3)", -1.),
                ("=RSQ(A1:A3,B1:B3)", 1.),
                ("=SLOPE(B1:B3,A1:A3)", -2.),
                ("=FORECAST.LINEAR(A3,B1:B3,A1:A3)", -2. * s),
                ("=STDEV.S(A1:A3)", s),
                ("=STDEV.P(B1:B3)", s * (8f64 / 3.).sqrt()),
            ],
        );
    }
}

#[test]
fn covariances_use_both_scales() {
    let s = 2f64.powi(600);
    check(
        &[-s, 0., s],
        &[3. / s, 0., -3. / s],
        &[
            ("=COVAR(A1:A3,B1:B3)", -2.),
            ("=COVARIANCE.P(A1:A3,B1:B3)", -2.),
            ("=COVARIANCE.S(A1:A3,B1:B3)", -3.),
            ("=CORREL(A1:A3,B1:B3)", -1.),
        ],
    );
}

#[test]
fn regression_corrects_for_a_rounded_mean() {
    let a = 2f64.powi(52);
    check(
        &[a, a + 1., a + 3.],
        &[a + 3., a + 2., a],
        &[
            ("=COVARIANCE.S(A1:A3,B1:B3)", -7. / 3.),
            ("=SLOPE(B1:B3,A1:A3)", -1.),
            ("=INTERCEPT(B1:B3,A1:A3)", 2. * a + 3.),
            ("=FORECAST(A2,B1:B3,A1:A3)-B2", 0.),
        ],
    );
}
