//! Проверка ожидаемых значений и сравнение двух документов.

use std::collections::{HashMap, HashSet};

use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Phrase};
use serde::Serialize;

use crate::{CommandError, items};

/// Ожидание вида `Итоги!C1=50`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expectation {
    pub at: String,
    pub value: String,
}

impl Expectation {
    /// Делит по первому знаку равенства вне кавычек имени листа.
    pub fn parse(text: &str) -> Result<Self, CommandError> {
        let mut quoted = false;
        let at = text.char_indices().find(|(_, symbol)| {
            quoted ^= *symbol == '\'';
            *symbol == '=' && !quoted
        });
        match at {
            Some((at, _)) if at > 0 => Ok(Self {
                at: text[..at].trim().to_owned(),
                value: text[at + 1..].to_owned(),
            }),
            _ => Err(CommandError::invalid(&Phrase::new(
                "ожидание записывается как «адрес=значение»",
                "write an expectation as \"address=value\"",
            ))),
        }
    }

    /// Прочитанное значение, если оно отличается от ожидаемого.
    pub fn check(
        &self,
        document: &OpenDocument,
        language: Language,
    ) -> Result<Option<String>, CommandError> {
        let found = items(document, Some(&self.at), language)?;
        let text: Vec<&str> = found.iter().map(|item| item.text.as_str()).collect();
        let text = text.join("\n");
        let exact = found.first().and_then(|item| item.details.get("value"));
        let wanted = self.value.trim().replace(',', ".").parse::<f64>().ok();
        let same_number = match (wanted, exact.and_then(serde_json::Value::as_f64)) {
            // Допуск — точность отображения Excel, 15 значащих цифр.
            (Some(wanted), Some(actual)) => (wanted - actual).abs() <= actual.abs() * 1e-14,
            _ => false,
        };
        let same_value = exact.and_then(serde_json::Value::as_str) == Some(&self.value);
        Ok((!same_number && !same_value && text != self.value).then_some(text))
    }
}

/// Сверяет ячейку с повторно открытой копией, включая пустую ячейку после
/// очистки. Для других адресов возвращает None. Даже скрытая формула участвует
/// в сравнении, но её текст не выходит за пределы редактора.
pub fn cell_matches_copy(
    document: &OpenDocument,
    copy: &OpenDocument,
    at: &str,
    language: Language,
) -> Option<bool> {
    let (OpenDocument::Sheets(original), OpenDocument::Sheets(saved)) = (document, copy) else {
        return None;
    };
    let original = original.session.model();
    let saved = saved.session.model();
    let (sheet, range) = original.parse_range(at, original.first_sheet()?)?;
    if !range.is_single() {
        return None;
    }
    let key = ro_calc::CellKey::new(sheet, range.start);
    let name = &original.book.sheet(sheet)?.name;
    let Some(other) = saved.book.sheet_by_name(name) else {
        return Some(false);
    };
    let target = ro_calc::CellKey::new(other.id, key.cell);
    Some(
        original.book.value(key) == saved.book.value(target)
            && original.hides_formula(key) == saved.hides_formula(target)
            && original.book.formula_text(key, language)
                == saved.book.formula_text(target, language)
            && original.shown(key, language).text == saved.shown(target, language).text,
    )
}

/// Различие между исходником и копией.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Difference {
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

type Described = Vec<(String, String)>;

/// Адреса с текстом. У ячейки к тексту добавлена формула.
fn describe(document: &OpenDocument, language: Language) -> Result<Described, CommandError> {
    let items = items(document, None, language)?;
    Ok(items
        .into_iter()
        .map(|item| {
            let formula = item.details.get("formula").and_then(|value| value.as_str());
            let text = match formula {
                Some(formula) => format!("{formula} → {}", item.text),
                None => item.text,
            };
            (item.at, text)
        })
        .collect())
}

/// Сравнивает текст и формулы двух документов одного вида. Оформление сюда не
/// входит. Адреса ячеек и фигур постоянны, остальные части сравниваются по
/// порядку: вставка абзаца не считается изменением следующих. Адрес относится
/// к исходнику, у добавленных частей — к копии.
pub fn compare(
    before: &OpenDocument,
    after: &OpenDocument,
    language: Language,
) -> Result<Vec<Difference>, CommandError> {
    let has_addresses = matches!(before.kind(), DocumentKind::Sheets | DocumentKind::Slides);
    let (before, after) = (describe(before, language)?, describe(after, language)?);
    Ok(if has_addresses {
        by_address(before, after)
    } else {
        by_order(&before, &after)
    })
}

fn by_address(before: Described, after: Described) -> Vec<Difference> {
    let known: HashSet<&String> = before.iter().map(|(at, _)| at).collect();
    let added = after.iter().filter(|(at, _)| !known.contains(at));
    let added: Vec<Difference> = added
        .map(|(at, text)| Difference {
            at: at.clone(),
            before: None,
            after: Some(text.clone()),
        })
        .collect();
    let mut left: HashMap<String, String> = after.into_iter().collect();
    let changed = before.into_iter().filter_map(|(at, before)| {
        let after = left.remove(&at);
        (after.as_ref() != Some(&before)).then_some(Difference {
            at,
            before: Some(before),
            after,
        })
    });
    changed.chain(added).collect()
}

fn by_order(before: &Described, after: &Described) -> Vec<Difference> {
    let same = |pair: &(&(String, String), &(String, String))| pair.0.1 == pair.1.1;
    let head = before.iter().zip(after).take_while(same).count();
    let tail = before[head..].iter().rev().zip(after[head..].iter().rev());
    let tail = tail.take_while(same).count();
    let before = &before[head..before.len() - tail];
    let after = &after[head..after.len() - tail];
    let (mut old, mut new) = (0, 0);
    let mut output = Vec::new();
    // Между общими частями удалённое и добавленное сопоставляется по порядку.
    let ends = [(before.len(), after.len())];
    for (next_old, next_new) in common(before, after).into_iter().chain(ends) {
        while old < next_old || new < next_new {
            let removed = (old < next_old).then(|| &before[old]);
            let added = (new < next_new).then(|| &after[new]);
            let at = removed.or(added).map(|(at, _)| at.clone());
            output.push(Difference {
                at: at.unwrap_or_default(),
                before: removed.map(|(_, text)| text.clone()),
                after: added.map(|(_, text)| text.clone()),
            });
            old += usize::from(removed.is_some());
            new += usize::from(added.is_some());
        }
        (old, new) = (next_old + 1, next_new + 1);
    }
    output
}

/// Самая длинная общая последовательность частей: пары номеров. Для очень
/// больших правок не ищется, тогда всё между концами считается изменённым.
fn common(before: &[(String, String)], after: &[(String, String)]) -> Vec<(usize, usize)> {
    const MAX_CELLS: usize = 16 << 20;
    let width = after.len() + 1;
    if before.len().saturating_mul(width) > MAX_CELLS {
        return Vec::new();
    }
    let mut lengths = vec![0_u32; (before.len() + 1) * width];
    for (old, (_, text)) in before.iter().enumerate().rev() {
        for (new, (_, other)) in after.iter().enumerate().rev() {
            let place = old * width + new;
            lengths[place] = if text == other {
                lengths[place + width + 1] + 1
            } else {
                lengths[place + width].max(lengths[place + 1])
            };
        }
    }
    let (mut old, mut new, mut pairs) = (0, 0, Vec::new());
    while old < before.len() && new < after.len() {
        if before[old].1 == after[new].1 {
            pairs.push((old, new));
            (old, new) = (old + 1, new + 1);
        } else if lengths[(old + 1) * width + new] >= lengths[old * width + new + 1] {
            old += 1;
        } else {
            new += 1;
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Described {
        let lines = text.split(' ').enumerate();
        lines
            .map(|(index, line)| (format!("p{}", index + 1), line.to_owned()))
            .collect()
    }

    fn diff(before: &str, after: &str) -> Vec<String> {
        by_order(&lines(before), &lines(after))
            .into_iter()
            .map(|found| {
                let text = |text: Option<String>| text.unwrap_or("-".into());
                format!("{} {} {}", found.at, text(found.before), text(found.after))
            })
            .collect()
    }

    #[test]
    fn insertion_does_not_shift_the_rest() {
        assert_eq!(diff("a b c", "a b c"), [""; 0]);
        assert_eq!(diff("a b c", "a x c"), ["p2 b x"]);
        assert_eq!(
            diff("a b c d e", "A b N c D e"),
            ["p1 a A", "p3 - N", "p4 d D"]
        );
        assert_eq!(diff("a b c d", "a d"), ["p2 b -", "p3 c -"]);
    }
}
