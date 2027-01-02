//! Численные методы, общие для групп функций. Модуль не знает о ячейках и ошибках
//! Excel: при недопустимых параметрах результат — NaN.

pub mod bessel;
pub mod distribution;
pub mod moments;
pub mod regression;
pub mod smoothing;
pub mod solve;
pub mod special;

/// Сумма с компенсацией погрешности по Нойманну. Длинные столбцы с копейками
/// складываются без накопления ошибки.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sum {
    total: f64,
    correction: f64,
}

impl Sum {
    pub fn add(&mut self, number: f64) {
        let next = self.total + number;
        self.correction += if self.total.abs() >= number.abs() {
            (self.total - next) + number
        } else {
            (number - next) + self.total
        };
        self.total = next;
    }

    pub fn value(&self) -> f64 {
        let result = self.total + self.correction;
        if result.is_finite() {
            result
        } else {
            self.total
        }
    }
}

pub fn sum(numbers: impl IntoIterator<Item = f64>) -> f64 {
    let mut total = Sum::default();
    for number in numbers {
        total.add(number);
    }
    total.value()
}

/// Округляет до 15 значащих цифр, как Excel хранит и сравнивает числа.
pub fn round15(number: f64) -> f64 {
    if number == 0.0 || !number.is_finite() {
        return number;
    }
    format!("{number:.14e}").parse().unwrap_or(number)
}

/// Сдвигает запятую в 15 значащих цифрах числа. Умножение на степень десяти
/// добавило бы свою погрешность: 939.0138241923374 дало бы лишнюю половину.
fn shifted(number: f64, digits: i32) -> f64 {
    let text = format!("{number:.14e}");
    let moved = text.split_once('e').and_then(|(digits_text, power)| {
        let power: i32 = power.parse().ok()?;
        format!("{digits_text}e{}", power + digits).parse().ok()
    });
    moved.unwrap_or(number)
}

/// Множитель `10^digits` для округления.
fn scale(number: f64, digits: i32, round: impl Fn(f64) -> f64) -> f64 {
    if digits > 300 || number == 0.0 || !number.is_finite() {
        return number;
    }
    if digits < -308 {
        return round(0.0);
    }
    let factor = 10f64.powi(digits.abs());
    if digits >= 0 {
        let scaled = number * factor;
        if scaled.abs() >= 9e15 || !scaled.is_finite() {
            return number;
        }
        // 2.675*100 = 267.49999999999994, но десятичное число равно 267.5.
        round(shifted(number, digits)) / factor
    } else {
        round(shifted(number, digits)) * factor
    }
}

/// Округление половины от нуля.
pub fn round(number: f64, digits: i32) -> f64 {
    scale(number, digits, f64::round)
}

pub fn round_up(number: f64, digits: i32) -> f64 {
    scale(number, digits, |x| x.abs().ceil().copysign(x))
}

pub fn round_down(number: f64, digits: i32) -> f64 {
    scale(number, digits, f64::trunc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compensated_sum_keeps_cents() {
        assert_eq!(sum(std::iter::repeat_n(0.1, 1_000_000)), 100_000.0);
        assert_eq!(sum([1e16, 1.0, -1e16]), 1.0);
    }

    #[test]
    fn rounds_decimal_halves() {
        // Умножение на 1e12 дало бы здесь ровно половину и лишнюю единицу.
        assert_eq!(round(939.013_824_192_337_4, 12), 939.013_824_192_337);
        assert_eq!(round(2.675, 2), 2.68);
        assert_eq!(round(-1.475, 2), -1.48);
        assert_eq!(round(1.005, 2), 1.01);
        assert_eq!(round(21.5, -1), 20.0);
        assert_eq!(round(626.3, -3), 1000.0);
        assert_eq!(round_up(3.2, 0), 4.0);
        assert_eq!(round_up(-3.14259, 1), -3.2);
        assert_eq!(round_down(31415.92654, -2), 31400.0);
        assert_eq!(
            round_up(0.28 * 100.0, 0),
            28.0,
            "28.000000000000004 равно 28"
        );
    }
}
