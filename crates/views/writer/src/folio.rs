//! Номера страниц и разделы, чьи колонтитулы на них стоят.

use ro_writer::{ParagraphId, Section, SectionStart};

/// Лист принадлежит разделу, с которого он начинается.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Folio {
    /// Последний абзац раздела, у последнего раздела — `None`.
    pub section: Option<ParagraphId>,
    pub number: u32,
    /// Первая страница раздела с особыми колонтитулами.
    pub is_first: bool,
}

/// Нумерует листы раздела. `first` — лист, где он начинается, `count` —
/// сколько всего листов стало.
pub(crate) fn extend(
    folios: &mut Vec<Folio>,
    end: Option<ParagraphId>,
    section: &Section,
    first: usize,
    count: usize,
) {
    let mut number = section.number.map(u32::from);
    if first < folios.len() {
        // Начало раздела делит лист с предыдущим: номер листа уже занят,
        // а отсчёт следующих идёт от него.
        let shared = folios.last().map_or(1, |folio| folio.number);
        number = Some(number.unwrap_or(shared) + 1);
    }
    let previous = folios.last().map_or(0, |folio| folio.number);
    let mut number = number.unwrap_or(previous + 1);
    if first >= folios.len() {
        // Word оставляет перед таким разделом пустую страницу при печати.
        number += match section.start {
            SectionStart::EvenPage => number % 2,
            SectionStart::OddPage => 1 - number % 2,
            _ => 0,
        };
    }
    for page in folios.len()..count {
        folios.push(Folio {
            section: end,
            number,
            is_first: section.has_first && page == first,
        });
        number += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_restart_continue_and_skip_to_parity() {
        let mut folios = Vec::new();
        let plain = Section::default();
        extend(&mut folios, Some(ParagraphId(0)), &plain, 0, 3);
        let even = Section {
            start: SectionStart::EvenPage,
            has_first: true,
            ..Section::default()
        };
        extend(&mut folios, Some(ParagraphId(1)), &even, 3, 5);
        let odd = Section {
            start: SectionStart::OddPage,
            ..Section::default()
        };
        extend(&mut folios, Some(ParagraphId(2)), &odd, 5, 6);
        let restarted = Section {
            start: SectionStart::Continuous,
            number: Some(1),
            ..Section::default()
        };
        // Начинается на шестом листе и переходит на седьмой.
        extend(&mut folios, None, &restarted, 5, 7);
        let numbers: Vec<_> = folios.iter().map(|folio| folio.number).collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5, 7, 2]);
        assert!(folios[3].is_first && !folios[4].is_first);
        assert_eq!(folios[5].section, Some(ParagraphId(2)));
        assert_eq!(folios[6].section, None);
    }
}
