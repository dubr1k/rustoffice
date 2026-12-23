//! Перенос по словам.

use crate::advance;

/// Строки надписи не шире `width`. Слово длиннее строки делится по буквам,
/// пробелы на месте переноса остаются в конце строки.
pub fn wrap(text: &str, width: f32, size: f32) -> Vec<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut output = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut filled = 0.0;
        // Место в строке, после которого её можно перенести.
        let mut space = None;
        for symbol in paragraph.chars() {
            let own = advance(symbol, size);
            let is_space = matches!(symbol, ' ' | '\t');
            if filled + own > width && !is_space && !line.is_empty() {
                let rest = line.split_off(space.take().unwrap_or(line.len()));
                output.push(std::mem::replace(&mut line, rest));
                filled = line.chars().map(|symbol| advance(symbol, size)).sum();
            }
            line.push(symbol);
            filled += own;
            if is_space {
                space = Some(line.len());
            }
        }
        output.push(line);
    }
    output
}
