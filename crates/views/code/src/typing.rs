//! Отступы при наборе кода.

use std::ops::Range;

use ro_view_kit::code::Indent;

/// Отступ строки, в которой стоит знак с этим номером, до него.
pub(crate) fn before(text: &str, at: usize) -> &str {
    let end = place(text, at);
    let start = text[..end].rfind('\n').map_or(0, |own| own + 1);
    &text[start..end]
}

/// Начало новой строки после `line`.
pub(crate) fn new_line(line: &str, opens: bool, step: Indent) -> String {
    let size = line.len() - line.trim_start().len();
    let more = if opens { step.step() } else { "" };
    format!("\n{}{more}", &line[..size])
}

/// Сдвигает строки выделения. Место и выделение считаются в знаках.
pub(crate) fn shift(
    text: &str,
    range: Range<usize>,
    back: bool,
    step: Indent,
) -> (String, Range<usize>) {
    let (from, to) = (place(text, range.start), place(text, range.end));
    let start = text[..from].rfind('\n').map_or(0, |own| own + 1);
    // Строка, в начале которой кончается выделение, остаётся на месте.
    let last = if to > from && text[..to].ends_with('\n') {
        to - 1
    } else {
        to
    };
    let end = text[last..].find('\n').map_or(text.len(), |own| last + own);
    let (shifted, [left, right]) =
        ro_view_kit::code::shift(&text[start..end], [from - start, to - start], back, step);
    let mut output = text.to_owned();
    output.replace_range(start..end, &shifted);
    let first = output[..start + left].chars().count();
    let last = first + output[start + left..start + right].chars().count();
    (output, first..last)
}
/// Место знака в байтах.
fn place(text: &str, at: usize) -> usize {
    text.char_indices()
        .nth(at)
        .map_or(text.len(), |(place, _)| place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_line_keeps_the_indent() {
        assert_eq!(before("а\n  бв", 5), "  б");
        assert_eq!(new_line("  б", false, Indent::Four), "\n  ");
        assert_eq!(new_line("If x Then", true, Indent::Four), "\n    ");
        assert_eq!(new_line("If x Then", true, Indent::Two), "\n  ");
        assert_eq!(new_line("If x Then", true, Indent::Tab), "\n\t");
    }

    #[test]
    fn lines_move_together_with_the_selection() {
        let (text, range) = shift("й\nц\n\nу\n", 2..6, false, Indent::Four);
        assert_eq!((text.as_str(), range), ("й\n    ц\n\n    у\n", 6..14));
        let (text, range) = shift(&text, 6..14, true, Indent::Four);
        assert_eq!((text.as_str(), range), ("й\nц\n\nу\n", 2..6));
        // Курсор внутри отступа не уходит на прошлую строку.
        assert_eq!(
            shift("а\n  б", 3..3, true, Indent::Two),
            ("а\nб".to_owned(), 2..2)
        );
    }

    #[test]
    fn selection_that_ends_at_a_line_start_skips_it() {
        assert_eq!(shift("a\nb", 0..2, false, Indent::Four).0, "    a\nb");
    }
}
