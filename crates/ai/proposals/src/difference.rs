//! Сравнение текста по словам для показа правки.

use ro_difference::{compare, words};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceKind {
    Same,
    Removed,
    Added,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub kind: PieceKind,
    pub text: String,
}

/// Превращает старый текст в новый наименьшим числом замен слов.
pub fn compare_words(before: &str, after: &str) -> Vec<Piece> {
    let (old, new) = (words(before), words(after));
    let mut output = Vec::new();
    let mut push = |kind, words: &[&str]| {
        if !words.is_empty() {
            let text = words.concat();
            output.push(Piece { kind, text });
        }
    };
    for step in compare(&old, &new) {
        if step.is_same {
            push(PieceKind::Same, &old[step.old]);
        } else {
            push(PieceKind::Removed, &old[step.old]);
            push(PieceKind::Added, &new[step.new]);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(before: &str, after: &str) -> String {
        let pieces = compare_words(before, after).into_iter();
        let pieces = pieces.map(|piece| match piece.kind {
            PieceKind::Same => piece.text,
            PieceKind::Removed => format!("[-{}]", piece.text),
            PieceKind::Added => format!("[+{}]", piece.text),
        });
        pieces.collect()
    }

    #[test]
    fn words_are_compared() {
        assert_eq!(shown("", ""), "");
        assert_eq!(shown("", "новое"), "[+новое]");
        assert_eq!(shown("старое", ""), "[-старое]");
        assert_eq!(shown("раз два три", "раз три"), "раз [-два ]три");
        assert_eq!(
            shown("Итог за март: 40.", "Итог за апрель: 50."),
            "Итог за [-март][+апрель]: [-40][+50]."
        );
    }

    #[test]
    fn both_texts_can_be_restored() {
        let (before, after) = ("а б в, г д — е!", "б в г, д е е? ж");
        let pieces = compare_words(before, after);
        let side = |skip| -> String {
            let pieces = pieces.iter().filter(|piece| piece.kind != skip);
            pieces.map(|piece| piece.text.as_str()).collect()
        };
        assert_eq!(side(PieceKind::Added), before);
        assert_eq!(side(PieceKind::Removed), after);
    }
}
