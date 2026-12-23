//! Настройки документа.

use ro_manuscript::{Manuscript, date};

/// Размер настроек Word 2002.
const SIZE: usize = 594;
/// Шаг табуляции в полдюйма.
const TAB_STEP: i32 = 720;
/// Строк со сведениями о документе. Все они уже есть в свойствах файла.
pub const LABELS: usize = 18;

pub fn write(manuscript: &Manuscript) -> Vec<u8> {
    let mut output = vec![0; SIZE];
    let mut word = |at: usize, value: u16| {
        output[at..at + 2].copy_from_slice(&value.to_le_bytes());
    };
    // Чётные страницы со своими колонтитулами, сноски внизу страницы.
    word(0, u16::from(manuscript.has_even) | 1 << 5);
    // Сноски считаются с единицы через весь документ.
    word(2, 1 << 2);
    let step = manuscript.tab_step.unwrap_or(TAB_STEP);
    word(10, step.clamp(1, 31_680) as u16);
    // Зона переноса слов.
    word(14, 360);
    // Концевые сноски тоже с единицы, в конце документа.
    word(52, 1 << 2);
    word(54, 3);
    // Вид страницы в масштабе 100 %.
    word(82, 1 | 100 << 3);
    // Сетка рисунков.
    for (at, value) in [
        (400, 1701),
        (402, 1984),
        (404, 180),
        (406, 180),
        (408, 0x8101),
    ] {
        word(at, value);
    }
    // В структуре видны все уровни.
    word(410, 9 << 1);
    // Концевые сноски отмечены римскими цифрами.
    word(494, 2);
    // Исправления и примечания видны.
    word(548, 0xF009);
    let created = date::to_packed(&manuscript.properties.created);
    let saved = date::to_packed(&manuscript.properties.modified);
    output[20..24].copy_from_slice(&created.to_le_bytes());
    output[24..28].copy_from_slice(&saved.to_le_bytes());
    output
}
