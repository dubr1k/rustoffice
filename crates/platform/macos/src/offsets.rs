use std::ops::Range;

/// Границы NSRange в кодовых единицах UTF-16 переводятся в байты документа.
/// Середину суррогатной пары, обратный и выходящий за текст диапазон отвергаем.
pub fn utf8_range(text: &str, utf16: Range<usize>) -> Option<Range<usize>> {
    let mut start = None;
    let mut units = 0;
    let mut symbols = text.chars();
    loop {
        let byte = text.len() - symbols.as_str().len();
        if units == utf16.start {
            start = Some(byte);
        }
        if units == utf16.end {
            return start.map(|first| first..byte);
        }
        if units > utf16.end {
            return None;
        }
        units += symbols.next()?.len_utf16();
    }
}
