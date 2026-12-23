//! Отступы при наборе кода.

use std::ops::Range;

/// Один шаг отступа.
pub(crate) const STEP: &str = "    ";

/// Отступ строки, в которой стоит знак с этим номером, до него.
pub(crate) fn before(text: &str, at: usize) -> &str {
    let end = place(text, at);
    let start = text[..end].rfind('\n').map_or(0, |own| own + 1);
    &text[start..end]
}

/// Начало новой строки после `line`.
pub(crate) fn new_line(line: &str, opens: bool) -> String {
    let size = line.len() - line.trim_start().len();
    let more = if opens { STEP } else { "" };
    format!("\n{}{more}", &line[..size])
}

/// Сдвигает строки выделения. Место и выделение считаются в знаках.
pub(crate) fn shift(text: &str, range: Range<usize>, back: bool) -> (String, Range<usize>) {
    let (from, to) = (place(text, range.start), place(text, range.end));
    let start = text[..from].rfind('\n').map_or(0, |own| own + 1);
    // Строка, в начале которой кончается выделение, остаётся на месте.
    let last = if to > from && text[..to].ends_with('\n') {
        to - 1
    } else {
        to
    };
    let end = text[last..].find('\n').map_or(text.len(), |own| last + own);
    let mut output = text[..start].to_owned();
    let (mut first, mut total) = (0isize, 0isize);
    for (number, line) in text[start..end].split('\n').enumerate() {
        if number > 0 {
            output.push('\n');
        }
        let change = match (back, line.is_empty()) {
            (_, true) => {
                continue;
            }
            (false, false) => {
                output.push_str(STEP);
                output.push_str(line);
                STEP.len() as isize
            }
            (true, false) => {
                let size = removable(line);
                output.push_str(&line[size..]);
                -(size as isize)
            }
        };
        if number == 0 {
            first = change;
        }
        total += change;
    }
    output.push_str(&text[end..]);
    let floor = text[..start].chars().count();
    let from = range.start.saturating_add_signed(first).max(floor);
    let to = range.end.saturating_add_signed(total).max(from);
    (output, from..to)
}

/// Сколько байт отступа убирает один шаг назад.
fn removable(line: &str) -> usize {
    if line.starts_with('\t') {
        return 1;
    }
    let spaces = line.bytes().take_while(|own| *own == b' ').count();
    spaces.min(STEP.len())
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
        assert_eq!(new_line("  б", false), "\n  ");
        assert_eq!(new_line("If x Then", true), "\n    ");
    }

    #[test]
    fn lines_move_together_with_the_selection() {
        let (text, range) = shift("й\nц\n\nу\n", 2..6, false);
        assert_eq!((text.as_str(), range), ("й\n    ц\n\n    у\n", 6..14));
        let (text, range) = shift(&text, 6..14, true);
        assert_eq!((text.as_str(), range), ("й\nц\n\nу\n", 2..6));
        // Курсор внутри отступа не уходит на прошлую строку.
        assert_eq!(shift("а\n  б", 3..3, true), ("а\nб".to_owned(), 2..2));
    }

    #[test]
    fn selection_that_ends_at_a_line_start_skips_it() {
        assert_eq!(shift("a\nb", 0..2, false).0, "    a\nb");
    }
}
