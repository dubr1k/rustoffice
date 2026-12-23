//! Кварталы в списке периодов. В XLSX квартала определённого года нет,
//! поэтому он хранится тремя месяцами.

use std::collections::BTreeSet;

/// Месяцы квартала, в который входит `2026-05`.
pub(super) fn around(month: &str) -> Vec<String> {
    let known = month.get(5..7).and_then(|text| text.parse::<u32>().ok());
    match (month.get(..4), known) {
        (Some(year), Some(known @ 1..=12)) => months(year, (known - 1) / 3),
        _ => vec![month.to_owned()],
    }
}

/// Месяцы для записи `2026-Q2`. `None`, если это не квартал.
pub fn quarter_months(text: &str) -> Option<Vec<String>> {
    let (year, quarter) = text.split_once('-')?;
    let quarter: u32 = quarter.strip_prefix(['Q', 'q'])?.parse().ok()?;
    let is_year = year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit());
    (is_year && (1..=4).contains(&quarter)).then(|| months(year, quarter - 1))
}

fn months(year: &str, quarter: u32) -> Vec<String> {
    let first = quarter * 3 + 1;
    (first..first + 3)
        .map(|month| format!("{year}-{month:02}"))
        .collect()
}

/// Обратное действие: полные кварталы называет одним словом.
pub fn folded(periods: &BTreeSet<String>) -> Vec<String> {
    let mut output = Vec::new();
    for period in periods {
        let own = match period.len() {
            7 => around(period),
            _ => Vec::new(),
        };
        if own.len() < 3 || !own.iter().all(|month| periods.contains(month)) {
            output.push(period.clone());
        } else if own[0] == *period {
            let quarter = period[5..].parse::<u32>().unwrap_or(1) / 3 + 1;
            output.push(format!("{}-Q{quarter}", &period[..4]));
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarters_and_months_agree() {
        assert_eq!(around("2026-05"), ["2026-04", "2026-05", "2026-06"]);
        assert_eq!(quarter_months("2026-Q2").unwrap(), around("2026-05"));
        assert_eq!(quarter_months("2026-Q5"), None);
        let mut periods = BTreeSet::from(["2025".to_owned(), "2026-07".to_owned()]);
        for quarter in ["2026-Q1", "2026-Q4"] {
            periods.extend(quarter_months(quarter).unwrap());
        }
        let shown = ["2025", "2026-Q1", "2026-07", "2026-Q4"];
        assert_eq!(folded(&periods), shown);
    }
}
