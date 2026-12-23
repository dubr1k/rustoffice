//! Комплексные числа в текстовой записи `3+4i`.

use super::Row;
use crate::eval::Call;
use crate::value::{ErrorKind, Value, general_text};

type Output = Result<Value, ErrorKind>;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Complex {
    re: f64,
    im: f64,
    suffix: char,
}

pub(super) const TABLE: &[Row] = &[
    ("COMPLEX", "sss?", |c| {
        let (re, im) = (c.number(0)?, c.number(1)?);
        let suffix = if c.is_missing(2) {
            "i".into()
        } else {
            c.text(2)?
        };
        let suffix = match &*suffix {
            "i" | "" => 'i',
            "j" => 'j',
            _ => return Err(ErrorKind::Value),
        };
        Complex { re, im, suffix }.output()
    }),
    ("IMABS", "s", |c| Ok(Value::number(read(c, 0)?.length()))),
    ("IMREAL", "s", |c| Ok(Value::number(read(c, 0)?.re))),
    ("IMAGINARY", "s", |c| Ok(Value::number(read(c, 0)?.im))),
    ("IMARGUMENT", "s", |c| {
        let z = read(c, 0)?;
        if z.re == 0.0 && z.im == 0.0 {
            return Err(ErrorKind::Div0);
        }
        Ok(Value::number(z.im.atan2(z.re)))
    }),
    ("IMCONJUGATE", "s", |c| {
        let z = read(c, 0)?;
        z.with(z.re, -z.im).output()
    }),
    ("IMSUM", "r+", |c| {
        fold(c, |a, b| Ok(a.with(a.re + b.re, a.im + b.im)))
    }),
    ("IMPRODUCT", "r+", |c| fold(c, |a, b| Ok(a.times(b)))),
    ("IMSUB", "ss", |c| {
        let (a, b) = pair(c)?;
        a.with(a.re - b.re, a.im - b.im).output()
    }),
    ("IMDIV", "ss", |c| {
        let (a, b) = pair(c)?;
        a.over(b)?.output()
    }),
    ("IMEXP", "s", |c| read(c, 0)?.exp().output()),
    ("IMLN", "s", |c| read(c, 0)?.ln()?.output()),
    ("IMLOG10", "s", |c| logarithm(c, std::f64::consts::LN_10)),
    ("IMLOG2", "s", |c| logarithm(c, std::f64::consts::LN_2)),
    ("IMPOWER", "ss", |c| {
        let z = read(c, 0)?;
        let power = c.number(1)?;
        if z.re == 0.0 && z.im == 0.0 {
            return if power > 0.0 {
                z.output()
            } else {
                Err(ErrorKind::Num)
            };
        }
        z.polar(z.length().powf(power), z.im.atan2(z.re) * power)
            .output()
    }),
    ("IMSQRT", "s", |c| {
        let z = read(c, 0)?;
        z.polar(z.length().sqrt(), z.im.atan2(z.re) / 2.0).output()
    }),
    ("IMSIN", "s", |c| read(c, 0)?.sin().output()),
    ("IMCOS", "s", |c| read(c, 0)?.cos().output()),
    ("IMTAN", "s", |c| {
        let z = read(c, 0)?;
        z.sin().over(z.cos())?.output()
    }),
    ("IMCOT", "s", |c| {
        let z = read(c, 0)?;
        z.cos().over(z.sin())?.output()
    }),
    ("IMSEC", "s", |c| read(c, 0)?.cos().inverse()?.output()),
    ("IMCSC", "s", |c| read(c, 0)?.sin().inverse()?.output()),
    ("IMSINH", "s", |c| read(c, 0)?.sinh().output()),
    ("IMCOSH", "s", |c| read(c, 0)?.cosh().output()),
    ("IMSECH", "s", |c| read(c, 0)?.cosh().inverse()?.output()),
    ("IMCSCH", "s", |c| read(c, 0)?.sinh().inverse()?.output()),
];

impl Complex {
    fn with(self, re: f64, im: f64) -> Self {
        Self { re, im, ..self }
    }

    fn polar(self, length: f64, angle: f64) -> Self {
        self.with(length * angle.cos(), length * angle.sin())
    }

    fn length(self) -> f64 {
        self.re.hypot(self.im)
    }

    fn times(self, other: Self) -> Self {
        self.with(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }

    fn over(self, other: Self) -> Result<Self, ErrorKind> {
        let scale = other.re * other.re + other.im * other.im;
        if scale == 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(self.with(
            (self.re * other.re + self.im * other.im) / scale,
            (self.im * other.re - self.re * other.im) / scale,
        ))
    }

    fn inverse(self) -> Result<Self, ErrorKind> {
        self.with(1.0, 0.0).over(self)
    }

    fn exp(self) -> Self {
        self.polar(self.re.exp(), self.im)
    }

    fn ln(self) -> Result<Self, ErrorKind> {
        if self.length() == 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(self.with(self.length().ln(), self.im.atan2(self.re)))
    }

    fn sin(self) -> Self {
        self.with(
            self.re.sin() * self.im.cosh(),
            self.re.cos() * self.im.sinh(),
        )
    }

    fn cos(self) -> Self {
        self.with(
            self.re.cos() * self.im.cosh(),
            -self.re.sin() * self.im.sinh(),
        )
    }

    fn sinh(self) -> Self {
        self.with(
            self.re.sinh() * self.im.cos(),
            self.re.cosh() * self.im.sin(),
        )
    }

    fn cosh(self) -> Self {
        self.with(
            self.re.cosh() * self.im.cos(),
            self.re.sinh() * self.im.sin(),
        )
    }

    fn output(self) -> Output {
        if !self.re.is_finite() || !self.im.is_finite() {
            return Err(ErrorKind::Num);
        }
        let imaginary = match self.im {
            1.0 => String::new(),
            -1.0 => "-".into(),
            im => general_text(im),
        };
        Ok(Value::from(match (self.re == 0.0, self.im == 0.0) {
            (_, true) => general_text(self.re),
            (true, false) => format!("{imaginary}{}", self.suffix),
            (false, false) => {
                let plus = if self.im > 0.0 { "+" } else { "" };
                format!("{}{plus}{imaginary}{}", general_text(self.re), self.suffix)
            }
        }))
    }
}

fn parse(text: &str) -> Option<Complex> {
    let real = |text: &str| text.parse::<f64>().ok().filter(|x| x.is_finite());
    let Some(suffix) = text.chars().last().filter(|last| matches!(last, 'i' | 'j')) else {
        return real(text).map(|re| Complex {
            re,
            im: 0.0,
            suffix: 'i',
        });
    };
    let body = &text[..text.len() - 1];
    // Знак мнимой части — последний, который не относится к показателю степени.
    let split = body
        .char_indices()
        .rev()
        .find(|(at, symbol)| matches!(symbol, '+' | '-') && !body[..*at].ends_with(['e', 'E']))
        .map_or(0, |(at, _)| at);
    let (re, im) = body.split_at(split);
    let im = match im {
        "" | "+" => 1.0,
        "-" => -1.0,
        number => real(number)?,
    };
    Some(Complex {
        re: if re.is_empty() { 0.0 } else { real(re)? },
        im,
        suffix,
    })
}

fn convert(value: &Value) -> Result<Complex, ErrorKind> {
    match value {
        Value::Number(re) => Ok(Complex {
            re: *re,
            im: 0.0,
            suffix: 'i',
        }),
        Value::Blank => Ok(Complex {
            re: 0.0,
            im: 0.0,
            suffix: 'i',
        }),
        Value::Text(text) => parse(text).ok_or(ErrorKind::Num),
        Value::Error(kind) => Err(*kind),
        _ => Err(ErrorKind::Value),
    }
}

fn read(call: &mut Call<'_, '_>, index: usize) -> Result<Complex, ErrorKind> {
    convert(&call.value(index))
}

fn pair(call: &mut Call<'_, '_>) -> Result<(Complex, Complex), ErrorKind> {
    let (a, b) = (read(call, 0)?, read(call, 1)?);
    Ok((
        Complex {
            suffix: shared(a, b)?,
            ..a
        },
        b,
    ))
}

/// Смешивать `i` и `j` нельзя.
fn shared(a: Complex, b: Complex) -> Result<char, ErrorKind> {
    match (a.im == 0.0, b.im == 0.0) {
        (true, _) => Ok(b.suffix),
        (_, true) => Ok(a.suffix),
        _ if a.suffix == b.suffix => Ok(a.suffix),
        _ => Err(ErrorKind::Value),
    }
}

fn logarithm(call: &mut Call<'_, '_>, scale: f64) -> Output {
    let z = read(call, 0)?.ln()?;
    z.with(z.re / scale, z.im / scale).output()
}

fn fold(
    call: &mut Call<'_, '_>,
    combine: fn(Complex, Complex) -> Result<Complex, ErrorKind>,
) -> Output {
    let mut total: Option<Complex> = None;
    for index in 0..call.len() {
        call.visit(index, |value, _| {
            let next = convert(value)?;
            total = Some(match total {
                None => next,
                Some(known) => Complex {
                    suffix: shared(known, next)?,
                    ..combine(known, next)?
                },
            });
            Ok(())
        })?;
    }
    total.ok_or(ErrorKind::Value)?.output()
}
