//! Адрес рисунка: лежит ли он рядом с документом.

/// Длиннее пути не бывают.
const MAX_LENGTH: usize = 4096;

/// Путь к файлу рисунка из адреса в документе, части разделены `/`. Путь с `/`
/// в начале отсчитывается от корня заметок.
///
/// `None` — адрес ведёт в сеть, на другой диск или записан с ошибкой. Такой
/// рисунок не загружается.
pub fn local_picture(target: &str) -> Option<String> {
    local_path(target.split(['#', '?']).next()?)
}

/// То же для пути без якоря и параметров.
pub(crate) fn local_path(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() || path.len() > MAX_LENGTH {
        return None;
    }
    let path = decode(path)?;
    // `//сервер/папка` и `\\сервер\папка` в Windows открывают сетевую папку,
    // двоеточие отделяет схему, диск или скрытый поток файла.
    let is_foreign = |symbol: char| matches!(symbol, ':' | '\\') || symbol.is_control();
    let is_local = !path.starts_with("//") && !path.contains(is_foreign);
    is_local.then_some(path)
}

/// Заменяет `%20` и подобные записи символами.
pub(crate) fn decode(text: &str) -> Option<String> {
    let mut output = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            output.push(byte);
            continue;
        }
        let mut rest = bytes.clone();
        let mut digit = || char::from(rest.next()?).to_digit(16);
        match (digit(), digit()) {
            (Some(high), Some(low)) => {
                output.push((high * 16 + low) as u8);
                bytes = rest;
            }
            // Отдельный знак процента остаётся собой.
            _ => output.push(byte),
        }
    }
    String::from_utf8(output).ok()
}
