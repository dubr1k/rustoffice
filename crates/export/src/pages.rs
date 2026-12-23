//! Выбор страниц: `1-3, 5, 8-`.

use std::ops::RangeInclusive;
use std::str::FromStr;

use crate::ExportError;

/// Номера страниц с единицы, как их набрали.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageChoice(Vec<RangeInclusive<usize>>);

impl PageChoice {
    /// Номера страниц с нуля, по возрастанию и без повторов.
    pub fn of(&self, count: usize) -> Result<Vec<usize>, ExportError> {
        let mut output = Vec::new();
        for range in &self.0 {
            let (first, last) = (*range.start(), *range.end());
            // Открытый диапазон продолжается до конца, остальные проверяются.
            let last = if last == usize::MAX { count } else { last };
            if first > count || last > count || first > last {
                return Err(ExportError::UnknownPage(first.max(last), count));
            }
            output.extend(first - 1..last);
        }
        output.sort_unstable();
        output.dedup();
        Ok(output)
    }
}

impl FromStr for PageChoice {
    type Err = ExportError;

    fn from_str(text: &str) -> Result<Self, ExportError> {
        let wrong = || ExportError::Pages(text.trim().to_owned());
        let number = |text: &str| -> Result<usize, ExportError> {
            let number = text.trim().parse().map_err(|_| wrong())?;
            if number == 0 {
                Err(wrong())
            } else {
                Ok(number)
            }
        };
        let part = |part: &str| match part.split_once(['-', '–', ':']) {
            None => number(part).map(|page| page..=page),
            Some((first, last)) => {
                let first = match first.trim() {
                    "" => 1,
                    first => number(first)?,
                };
                let last = match last.trim() {
                    "" => usize::MAX,
                    last => number(last)?,
                };
                if first > last {
                    Err(wrong())
                } else {
                    Ok(first..=last)
                }
            }
        };
        let parts: Result<Vec<_>, _> = text.split([',', ';']).map(part).collect();
        Ok(Self(parts?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(text: &str, count: usize) -> Option<Vec<usize>> {
        text.parse::<PageChoice>().ok()?.of(count).ok()
    }

    #[test]
    fn reads_ranges() {
        assert_eq!(pages("1-3, 5", 9), Some(vec![0, 1, 2, 4]));
        assert_eq!(pages("8-", 9), Some(vec![7, 8]));
        assert_eq!(pages("-2; 2", 9), Some(vec![0, 1]));
        for wrong in ["", "0", "3-1", "a", "10", "2-10", "1,,2", "11-"] {
            assert_eq!(pages(wrong, 9), None, "{wrong}");
        }
    }
}
