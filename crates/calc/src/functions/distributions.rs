//! Распределения вероятностей.

use super::Row;
use crate::eval::Call;
use crate::numeric::{distribution as dist, special};
use crate::value::{ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("NORM.DIST", "ssss", |c| normal(c, 3)),
    ("NORMDIST", "ssss", |c| normal(c, 3)),
    ("NORM.S.DIST", "ss", |c| {
        let z = c.number(0)?;
        Ok(Value::number(if c.bool(1)? {
            dist::normal_cdf(z)
        } else {
            dist::normal_pdf(z)
        }))
    }),
    ("NORMSDIST", "s", |c| {
        Ok(Value::number(dist::normal_cdf(c.number(0)?)))
    }),
    ("NORM.INV", "sss", normal_inverse),
    ("NORMINV", "sss", normal_inverse),
    ("NORM.S.INV", "s", |c| {
        Ok(Value::number(dist::normal_inv(open_share(c.number(0)?)?)))
    }),
    ("NORMSINV", "s", |c| {
        Ok(Value::number(dist::normal_inv(open_share(c.number(0)?)?)))
    }),
    ("PHI", "s", |c| {
        Ok(Value::number(dist::normal_pdf(c.number(0)?)))
    }),
    ("GAUSS", "s", |c| {
        Ok(Value::number(dist::normal_cdf(c.number(0)?) - 0.5))
    }),
    ("LOGNORM.DIST", "ssss", |c| {
        let cumulative = c.bool(3)?;
        lognormal(c, cumulative)
    }),
    ("LOGNORMDIST", "sss", |c| lognormal(c, true)),
    ("LOGNORM.INV", "sss", lognormal_inverse),
    ("LOGINV", "sss", lognormal_inverse),
    ("T.DIST", "sss", |c| {
        let (x, freedom) = (c.number(0)?, degrees(c, 1)?);
        Ok(Value::number(if c.bool(2)? {
            dist::student_cdf(x, freedom)
        } else {
            dist::student_pdf(x, freedom)
        }))
    }),
    ("T.DIST.RT", "ss", |c| {
        let (x, freedom) = (c.number(0)?, degrees(c, 1)?);
        Ok(Value::number(dist::student_cdf(-x, freedom)))
    }),
    ("T.DIST.2T", "ss", |c| student(c, 2.0)),
    ("TDIST", "sss", |c| {
        let tails = c.integer(2)?;
        if !(1..=2).contains(&tails) {
            return Err(ErrorKind::Num);
        }
        student(c, tails as f64)
    }),
    ("T.INV", "ss", |c| {
        let (p, freedom) = (open_share(c.number(0)?)?, degrees(c, 1)?);
        Ok(Value::number(dist::student_inv(p, freedom)))
    }),
    ("T.INV.2T", "ss", student_two_tails),
    ("TINV", "ss", student_two_tails),
    ("CHISQ.DIST", "sss", |c| {
        let (x, freedom) = (not_negative(c.number(0)?)?, degrees(c, 1)?);
        Ok(Value::number(if c.bool(2)? {
            dist::gamma_cdf(x, freedom / 2.0, 2.0)
        } else {
            dist::gamma_pdf(x, freedom / 2.0, 2.0)
        }))
    }),
    ("CHISQ.DIST.RT", "ss", chi_tail),
    ("CHIDIST", "ss", chi_tail),
    ("CHISQ.INV", "ss", |c| {
        let (p, freedom) = (share(c.number(0)?)?, degrees(c, 1)?);
        Ok(Value::number(dist::gamma_inv(p, freedom / 2.0, 2.0)))
    }),
    ("CHISQ.INV.RT", "ss", chi_tail_inverse),
    ("CHIINV", "ss", chi_tail_inverse),
    ("F.DIST", "ssss", |c| {
        let x = not_negative(c.number(0)?)?;
        let (d1, d2) = (degrees(c, 1)?, degrees(c, 2)?);
        Ok(Value::number(if c.bool(3)? {
            dist::fisher_cdf(x, d1, d2)
        } else {
            dist::fisher_pdf(x, d1, d2)
        }))
    }),
    ("F.DIST.RT", "sss", fisher_tail),
    ("FDIST", "sss", fisher_tail),
    ("F.INV", "sss", |c| {
        let p = share(c.number(0)?)?;
        Ok(Value::number(dist::fisher_inv(
            p,
            degrees(c, 1)?,
            degrees(c, 2)?,
        )))
    }),
    ("F.INV.RT", "sss", fisher_tail_inverse),
    ("FINV", "sss", fisher_tail_inverse),
    ("GAMMA.DIST", "ssss", gamma),
    ("GAMMADIST", "ssss", gamma),
    ("GAMMA.INV", "sss", gamma_inverse),
    ("GAMMAINV", "sss", gamma_inverse),
    ("GAMMA", "s", |c| {
        let x = c.number(0)?;
        if x <= 0.0 && x.fract() == 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number(special::gamma(x)))
    }),
    ("GAMMALN", "s", |c| {
        Ok(Value::number(special::ln_gamma(positive(c.number(0)?)?)))
    }),
    ("GAMMALN.PRECISE", "s", |c| {
        Ok(Value::number(special::ln_gamma(positive(c.number(0)?)?)))
    }),
    ("BETA.DIST", "sssss?s?", |c| {
        let cumulative = c.bool(3)?;
        beta(c, cumulative, 4)
    }),
    ("BETADIST", "ssss?s?", |c| beta(c, true, 3)),
    ("BETA.INV", "ssss?s?", beta_inverse),
    ("BETAINV", "ssss?s?", beta_inverse),
    ("BINOM.DIST", "ssss", binomial),
    ("BINOMDIST", "ssss", binomial),
    ("BINOM.DIST.RANGE", "ssss?", |c| {
        let (n, p) = (c.number(0)?.trunc(), share(c.number(1)?)?);
        let low = c.number(2)?.trunc();
        let high = c.number_or(3, low)?.trunc();
        if n < 0.0 || !(0.0..=n).contains(&low) || !(low..=n).contains(&high) {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number(if low == high {
            dist::binomial_pmf(low, n, p)
        } else {
            dist::binomial_cdf(high, n, p) - dist::binomial_cdf(low - 1.0, n, p)
        }))
    }),
    ("BINOM.INV", "sss", binomial_inverse),
    ("CRITBINOM", "sss", binomial_inverse),
    ("NEGBINOM.DIST", "ssss", |c| {
        let cumulative = c.bool(3)?;
        negative_binomial(c, cumulative)
    }),
    ("NEGBINOMDIST", "sss", |c| negative_binomial(c, false)),
    ("HYPGEOM.DIST", "sssss", |c| {
        let cumulative = c.bool(4)?;
        hypergeometric(c, cumulative)
    }),
    ("HYPGEOMDIST", "ssss", |c| hypergeometric(c, false)),
    ("POISSON.DIST", "sss", poisson),
    ("POISSON", "sss", poisson),
    ("EXPON.DIST", "sss", exponential),
    ("EXPONDIST", "sss", exponential),
    ("WEIBULL.DIST", "ssss", weibull),
    ("WEIBULL", "ssss", weibull),
    ("FISHER", "s", |c| {
        let x = c.number(0)?;
        if x.abs() >= 1.0 {
            Err(ErrorKind::Num)
        } else {
            Ok(Value::number(x.atanh()))
        }
    }),
    ("FISHERINV", "s", |c| Ok(Value::number(c.number(0)?.tanh()))),
    ("CONFIDENCE", "sss", |c| confidence(c, false)),
    ("CONFIDENCE.NORM", "sss", |c| confidence(c, false)),
    ("CONFIDENCE.T", "sss", |c| confidence(c, true)),
];

fn positive(x: f64) -> Result<f64, ErrorKind> {
    if x > 0.0 { Ok(x) } else { Err(ErrorKind::Num) }
}

fn not_negative(x: f64) -> Result<f64, ErrorKind> {
    if x >= 0.0 { Ok(x) } else { Err(ErrorKind::Num) }
}

fn share(p: f64) -> Result<f64, ErrorKind> {
    if (0.0..=1.0).contains(&p) {
        Ok(p)
    } else {
        Err(ErrorKind::Num)
    }
}

fn open_share(p: f64) -> Result<f64, ErrorKind> {
    if p > 0.0 && p < 1.0 {
        Ok(p)
    } else {
        Err(ErrorKind::Num)
    }
}

/// Число степеней свободы: целая часть не меньше единицы.
fn degrees(call: &mut Call<'_, '_>, index: usize) -> Result<f64, ErrorKind> {
    let freedom = call.number(index)?.trunc();
    if (1.0..=1e10).contains(&freedom) {
        Ok(freedom)
    } else {
        Err(ErrorKind::Num)
    }
}

fn normal(call: &mut Call<'_, '_>, cumulative: usize) -> Output {
    let (x, mean) = (call.number(0)?, call.number(1)?);
    let deviation = positive(call.number(2)?)?;
    let z = (x - mean) / deviation;
    Ok(Value::number(if call.bool(cumulative)? {
        dist::normal_cdf(z)
    } else {
        dist::normal_pdf(z) / deviation
    }))
}

fn normal_inverse(call: &mut Call<'_, '_>) -> Output {
    let p = open_share(call.number(0)?)?;
    let mean = call.number(1)?;
    let deviation = positive(call.number(2)?)?;
    Ok(Value::number(mean + deviation * dist::normal_inv(p)))
}

fn lognormal(call: &mut Call<'_, '_>, cumulative: bool) -> Output {
    let x = positive(call.number(0)?)?;
    let mean = call.number(1)?;
    let deviation = positive(call.number(2)?)?;
    let z = (x.ln() - mean) / deviation;
    Ok(Value::number(if cumulative {
        dist::normal_cdf(z)
    } else {
        dist::normal_pdf(z) / (deviation * x)
    }))
}

fn lognormal_inverse(call: &mut Call<'_, '_>) -> Output {
    let p = open_share(call.number(0)?)?;
    let mean = call.number(1)?;
    let deviation = positive(call.number(2)?)?;
    Ok(Value::number(
        (mean + deviation * dist::normal_inv(p)).exp(),
    ))
}

fn student(call: &mut Call<'_, '_>, tails: f64) -> Output {
    let x = not_negative(call.number(0)?)?;
    Ok(Value::number(
        dist::student_tail(x, degrees(call, 1)?) * tails,
    ))
}

fn student_two_tails(call: &mut Call<'_, '_>) -> Output {
    let p = positive(share(call.number(0)?)?)?;
    Ok(Value::number(dist::student_tail_inv(
        p / 2.0,
        degrees(call, 1)?,
    )))
}

fn chi_tail(call: &mut Call<'_, '_>) -> Output {
    let x = not_negative(call.number(0)?)?;
    Ok(Value::number(dist::chi_squared_tail(x, degrees(call, 1)?)))
}

fn chi_tail_inverse(call: &mut Call<'_, '_>) -> Output {
    let p = positive(share(call.number(0)?)?)?;
    Ok(Value::number(dist::chi_squared_tail_inv(
        p,
        degrees(call, 1)?,
    )))
}

fn fisher_tail(call: &mut Call<'_, '_>) -> Output {
    let x = not_negative(call.number(0)?)?;
    Ok(Value::number(dist::fisher_tail(
        x,
        degrees(call, 1)?,
        degrees(call, 2)?,
    )))
}

fn fisher_tail_inverse(call: &mut Call<'_, '_>) -> Output {
    let p = positive(share(call.number(0)?)?)?;
    Ok(Value::number(dist::fisher_tail_inv(
        p,
        degrees(call, 1)?,
        degrees(call, 2)?,
    )))
}

fn gamma(call: &mut Call<'_, '_>) -> Output {
    let x = not_negative(call.number(0)?)?;
    let (shape, scale) = (positive(call.number(1)?)?, positive(call.number(2)?)?);
    Ok(Value::number(if call.bool(3)? {
        dist::gamma_cdf(x, shape, scale)
    } else {
        dist::gamma_pdf(x, shape, scale)
    }))
}

fn gamma_inverse(call: &mut Call<'_, '_>) -> Output {
    let p = share(call.number(0)?)?;
    let (shape, scale) = (positive(call.number(1)?)?, positive(call.number(2)?)?);
    if p == 1.0 {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(dist::gamma_inv(p, shape, scale)))
}

fn beta(call: &mut Call<'_, '_>, cumulative: bool, bounds: usize) -> Output {
    let x = call.number(0)?;
    let (a, b) = (positive(call.number(1)?)?, positive(call.number(2)?)?);
    let (low, high) = (
        call.number_or(bounds, 0.0)?,
        call.number_or(bounds + 1, 1.0)?,
    );
    if low >= high || !(low..=high).contains(&x) {
        return Err(ErrorKind::Num);
    }
    let unit = (x - low) / (high - low);
    Ok(Value::number(if cumulative {
        dist::beta_cdf(unit, a, b)
    } else {
        dist::beta_pdf(unit, a, b) / (high - low)
    }))
}

fn beta_inverse(call: &mut Call<'_, '_>) -> Output {
    let p = call.number(0)?;
    // Вероятность 1 допустима и даёт верхнюю границу, ноль — ошибка.
    if p <= 0.0 || p > 1.0 {
        return Err(ErrorKind::Num);
    }
    let (a, b) = (positive(call.number(1)?)?, positive(call.number(2)?)?);
    let (low, high) = (call.number_or(3, 0.0)?, call.number_or(4, 1.0)?);
    if low >= high {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(if p >= 1.0 {
        high
    } else {
        low + (high - low) * dist::beta_inv(p, a, b)
    }))
}

fn binomial(call: &mut Call<'_, '_>) -> Output {
    let (k, n) = (call.number(0)?.trunc(), call.number(1)?.trunc());
    let p = share(call.number(2)?)?;
    if !(0.0..=n).contains(&k) {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(if call.bool(3)? {
        dist::binomial_cdf(k, n, p)
    } else {
        dist::binomial_pmf(k, n, p)
    }))
}

fn binomial_inverse(call: &mut Call<'_, '_>) -> Output {
    let n = not_negative(call.number(0)?.trunc())?;
    let p = share(call.number(1)?)?;
    let alpha = open_share(call.number(2)?)?;
    Ok(Value::number(dist::binomial_inv(n, p, alpha)))
}

fn negative_binomial(call: &mut Call<'_, '_>, cumulative: bool) -> Output {
    let (failures, successes) = (call.number(0)?.trunc(), call.number(1)?.trunc());
    let p = share(call.number(2)?)?;
    if failures < 0.0 || successes < 1.0 || p == 0.0 {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(if cumulative {
        dist::negative_binomial_cdf(failures, successes, p)
    } else {
        dist::negative_binomial_pmf(failures, successes, p)
    }))
}

fn hypergeometric(call: &mut Call<'_, '_>, cumulative: bool) -> Output {
    let k = call.number(0)?.trunc();
    let draws = call.number(1)?.trunc();
    let successes = call.number(2)?.trunc();
    let population = call.number(3)?.trunc();
    if k < 0.0
        || population <= 0.0
        || !(0.0..=population).contains(&draws)
        || !(0.0..=population).contains(&successes)
        || k > draws.min(successes)
        || k < draws - population + successes
    {
        return Err(ErrorKind::Num);
    }
    let pmf = |k: f64| dist::hypergeometric_pmf(k, draws, successes, population);
    Ok(Value::number(if cumulative {
        crate::numeric::sum((0..=k as u64).map(|step| pmf(step as f64))).min(1.0)
    } else {
        pmf(k)
    }))
}

fn poisson(call: &mut Call<'_, '_>) -> Output {
    let k = not_negative(call.number(0)?.trunc())?;
    let mean = not_negative(call.number(1)?)?;
    Ok(Value::number(if call.bool(2)? {
        dist::poisson_cdf(k, mean)
    } else {
        dist::poisson_pmf(k, mean)
    }))
}

fn exponential(call: &mut Call<'_, '_>) -> Output {
    let x = not_negative(call.number(0)?)?;
    let rate = positive(call.number(1)?)?;
    Ok(Value::number(if call.bool(2)? {
        -(-rate * x).exp_m1()
    } else {
        rate * (-rate * x).exp()
    }))
}

fn weibull(call: &mut Call<'_, '_>) -> Output {
    let x = not_negative(call.number(0)?)?;
    let (shape, scale) = (positive(call.number(1)?)?, positive(call.number(2)?)?);
    let power = (x / scale).powf(shape);
    Ok(Value::number(if call.bool(3)? {
        -(-power).exp_m1()
    } else {
        shape / scale * (x / scale).powf(shape - 1.0) * (-power).exp()
    }))
}

fn confidence(call: &mut Call<'_, '_>, by_student: bool) -> Output {
    let alpha = open_share(call.number(0)?)?;
    let deviation = positive(call.number(1)?)?;
    let size = call.number(2)?.trunc();
    if size < 1.0 {
        return Err(ErrorKind::Num);
    }
    let quantile = if by_student {
        if size == 1.0 {
            return Err(ErrorKind::Div0);
        }
        dist::student_tail_inv(alpha / 2.0, size - 1.0)
    } else {
        -dist::normal_inv(alpha / 2.0)
    };
    Ok(Value::number(quantile * deviation / size.sqrt()))
}
