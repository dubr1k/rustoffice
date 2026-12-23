//! Страницы документа, которые относятся к вопросу. Большой PDF целиком модель
//! не примет, а молча обрезать его нельзя: выбранные страницы видны до
//! отправки.

use std::collections::{HashMap, HashSet};

use ro_documents::OpenDocument;
use ro_session::{DocumentId, Revision};

use crate::LIMIT;
use crate::context::parts;

/// Слова страниц одной ревизии документа.
#[derive(Debug)]
pub struct Pages {
    document: DocumentId,
    revision: Revision,
    pages: Vec<Page>,
    /// На скольких страницах встречается слово.
    spread: HashMap<String, usize>,
}

#[derive(Debug, Default)]
struct Page {
    size: usize,
    words: HashMap<String, usize>,
}

/// Что из документа увидит модель.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    /// Номера страниц по порядку, с единицы.
    pub pages: Vec<usize>,
    /// Сколько страниц с текстом в документе.
    pub total: usize,
}

impl Chosen {
    pub fn is_whole(&self) -> bool {
        self.pages.len() == self.total
    }

    /// Адреса для снимка.
    pub fn scope(&self) -> Vec<String> {
        self.pages.iter().map(usize::to_string).collect()
    }
}

impl Pages {
    /// Читает весь PDF. На больших файлах это заметно, поэтому работа фоновая.
    pub fn of(document: &OpenDocument) -> Option<Self> {
        let OpenDocument::Pdf(opened) = document else {
            return None;
        };
        let mut spread = HashMap::new();
        let count = opened.session.model().pages.len();
        let pages = (1..=count).map(|number| {
            let mut page = Page::default();
            let mut is_blank = true;
            let read = parts(document, &number.to_string(), &mut |part| {
                page.size += part.size();
                is_blank &= part.text.trim().is_empty();
                for word in stems(&part.text) {
                    *page.words.entry(word).or_default() += 1;
                }
                true
            });
            if read.is_err() || is_blank {
                return Page::default();
            }
            for word in page.words.keys() {
                *spread.entry(word.clone()).or_default() += 1;
            }
            page
        });
        Some(Self {
            document: document.id(),
            revision: document.revision(),
            pages: pages.collect(),
            spread,
        })
    }

    pub fn is_current(&self, document: &OpenDocument) -> bool {
        self.document == document.id() && self.revision == document.revision()
    }

    /// Весь документ, а если он не помещается — страницы, где слова вопроса
    /// встречаются чаще. Когда таких слов нет, берётся начало.
    pub fn choose(&self, question: &str) -> Chosen {
        let known: Vec<usize> = (0..self.pages.len())
            .filter(|index| self.pages[*index].size > 0)
            .collect();
        let total = known.len();
        let words: HashSet<String> = stems(question).collect();
        let mut rated: Vec<(f64, usize)> = known
            .iter()
            .map(|index| (self.weight(&self.pages[*index], &words), *index))
            .collect();
        rated.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let is_found = rated.first().is_some_and(|(weight, _)| *weight > 0.0);
        let size: usize = known.iter().map(|index| self.pages[*index].size).sum();
        if size > LIMIT && is_found {
            rated.retain(|(weight, _)| *weight > 0.0);
        }
        let mut left = LIMIT;
        let mut pages = Vec::new();
        for (_, index) in rated {
            if let Some(rest) = left.checked_sub(self.pages[index].size) {
                left = rest;
                pages.push(index + 1);
            }
        }
        pages.sort_unstable();
        Chosen { pages, total }
    }

    /// Редкое слово вопроса важнее частого, повторы на странице важны всё
    /// меньше.
    fn weight(&self, page: &Page, words: &HashSet<String>) -> f64 {
        let all = self.pages.len() as f64;
        let known = words.iter().filter_map(|word| {
            let count = *page.words.get(word)? as f64;
            let spread = *self.spread.get(word)? as f64;
            Some(count / (count + 1.0) * (1.0 + all / spread).ln())
        });
        known.sum()
    }
}

/// Начала слов. Окончания меняются по падежам, поэтому не сравниваются.
fn stems(text: &str) -> impl Iterator<Item = String> + '_ {
    const LONGEST: usize = 5;
    const SHORTEST: usize = 3;
    let words = text.split(|letter: char| !letter.is_alphanumeric());
    words.filter_map(|word| {
        let is_number = word.chars().any(char::is_numeric);
        let limit = if is_number { usize::MAX } else { LONGEST };
        let word: String = word
            .chars()
            .flat_map(char::to_lowercase)
            .map(|letter| if letter == 'ё' { 'е' } else { letter })
            .take(limit)
            .collect();
        (is_number || word.chars().count() >= SHORTEST).then_some(word)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(texts: &[&str]) -> Pages {
        let mut spread = HashMap::new();
        let pages = texts.iter().map(|text| {
            let mut words = HashMap::new();
            for word in stems(text) {
                *words.entry(word).or_default() += 1;
            }
            for word in words.keys() {
                *spread.entry(word.clone()).or_default() += 1;
            }
            Page {
                size: LIMIT / 2,
                words,
            }
        });
        let document = OpenDocument::blank(
            ro_documents::DocumentKind::Markdown,
            &ro_documents::OpenOptions::default(),
        )
        .unwrap();
        Pages {
            document: document.id(),
            revision: document.revision(),
            pages: pages.collect(),
            spread,
        }
    }

    #[test]
    fn pages_with_the_words_of_the_question_are_chosen() {
        let known = pages(&[
            "Введение и порядок работы",
            "Оплата счёта в течение 10 дней",
            "Ответственность сторон",
            "Порядок оплаты и счета",
        ]);
        let chosen = known.choose("Когда нужно оплатить счёт?");
        assert_eq!((chosen.pages.clone(), chosen.total), (vec![2, 4], 4));
        assert!(!chosen.is_whole());
        assert_eq!(known.choose("Кто автор?").pages, [1, 2]);
        assert_eq!(known.choose("10").pages, [2]);
    }
}
