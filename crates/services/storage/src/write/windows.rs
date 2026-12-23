//! Отметка Windows о происхождении файла.
//!
//! Windows записывает в поток NTFS `Zone.Identifier`, что файл получен из
//! интернета или с другого компьютера. По этой отметке Office открывает
//! документ в защищённом просмотре и блокирует его макросы. Новая версия
//! файла создаётся заново, поэтому отметку нужно перенести явно, иначе
//! сохранённый документ выглядел бы местным.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const ORIGIN: &str = ":Zone.Identifier";
/// Обычная отметка занимает десятки байт. Больший поток не читаем целиком.
const MAX_MARK: u64 = 64 * 1024;
/// Отметка «из интернета», если прочитать настоящую не удалось.
const INTERNET: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

/// Отметка файла. `None` — отметки нет или том не знает потоков. Если
/// отметка есть, но прочитать её нельзя, файл считается полученным из
/// интернета: ошибка не должна снимать защиту.
pub(super) fn read_origin(path: &Path) -> Option<Vec<u8>> {
    let file = match File::open(stream(path)) {
        Ok(file) => file,
        Err(error) if is_absent(&error) => return None,
        Err(_) => return Some(INTERNET.to_vec()),
    };
    let mut mark = Vec::new();
    match file.take(MAX_MARK + 1).read_to_end(&mut mark) {
        Ok(size) if size as u64 <= MAX_MARK => Some(mark),
        _ => Some(INTERNET.to_vec()),
    }
}

/// Записывает отметку. Ошибка означает, что том её не хранит или запись
/// запрещена: решение принимает вызывающий.
pub(super) fn write_origin(path: &Path, mark: &[u8]) -> io::Result<()> {
    fs::write(stream(path), mark)
}

/// Нет файла, потока или поддержки потоков на томе. Коды Win32: 2 и 3 — нет
/// файла или пути, 123 — недопустимое имя на FAT, 87 и 50 — сетевая папка
/// без потоков, 1 — функция не поддерживается файловой системой.
fn is_absent(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
        || matches!(error.raw_os_error(), Some(1 | 2 | 3 | 50 | 87 | 123))
}

fn stream(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ORIGIN);
    PathBuf::from(name)
}
