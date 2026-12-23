//! Какой абзац нового текста каким был раньше.

use std::hash::Hash;

use crate::text::story::Changes;

/// Прежний и новый номер. Одного из них нет у удалённого и у добавленного.
pub type Pair = (Option<usize>, Option<usize>);

/// Сопоставляет элементы по порядку. На изменённом участке первый прежний
/// считается первым новым: чаще всего абзац правят, а не заменяют другим.
pub fn pairs<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<Pair> {
    let mut output = Vec::new();
    for step in ro_difference::compare(old, new) {
        let (mut old, mut new) = (step.old, step.new);
        loop {
            match (old.next(), new.next()) {
                (None, None) => break,
                own => output.push(own),
            }
        }
    }
    output
}

/// Правки текста, все абзацы которого видны редактору.
pub fn lines(before: &[String], after: &[String]) -> Changes {
    let mut changes = Changes::default();
    let mut last = None;
    for pair in pairs(before, after) {
        match pair {
            (Some(old), Some(new)) => {
                if before[old] != after[new] {
                    let own = (before[old].clone(), after[new].clone());
                    changes.texts.insert(old, own);
                }
                last = Some(old);
            }
            (Some(old), None) => {
                changes.removed.insert(old);
            }
            (None, Some(new)) => changes.added.push((last, after[new].clone())),
            (None, None) => {}
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edited_paragraphs_keep_their_place() {
        let own = |items: &[&str]| {
            items
                .iter()
                .map(|own| (*own).to_owned())
                .collect::<Vec<_>>()
        };
        let changes = lines(&own(&["а", "б", "в"]), &own(&["а", "б1", "б2", "в"]));
        assert_eq!(changes.texts[&1], ("б".to_owned(), "б1".to_owned()));
        assert_eq!(changes.added, [(Some(1), "б2".to_owned())]);
        let changes = lines(&own(&["а", "б"]), &own(&["б"]));
        assert_eq!(changes.removed.into_iter().collect::<Vec<_>>(), [0]);
    }
}
