//! Файлы Markdown с переводами строк Windows.

use ro_i18n::Language;

use crate::load::Prose;

fn windows(text: &str) -> Vec<u8> {
    text.replace('\n', "\r\n").into_bytes()
}

pub fn report(language: Language) -> Vec<u8> {
    windows(language.pick(
        "# План закрытия месяца\n\n\
         - [x] Собрать накладные\n- [ ] Сверить отчёт\n- [ ] Отправить презентацию\n\n\
         | Показатель | Значение |\n|---|---:|\n| Итог месяца | 37,5 |\n",
        "# Month-end plan\n\n\
         - [x] Collect the invoices\n- [ ] Check the report\n- [ ] Send the deck\n\n\
         | Measure | Value |\n|---|---:|\n| Monthly total | 37.5 |\n",
    ))
}

/// Вложенный список задач, таблица, код, ссылка и формула. Отступы, маркеры и
/// пробелы в конце строк намеренно разные.
pub fn m01() -> Vec<u8> {
    windows(
        "# Отчёт за Июнь\n\n\
         Итог: **37,5** рубля. [Подробности](https://example.com/report \"Отчёт\").\x20\x20\n\
         Следующая строка.\n\n\
         * [ ] Проверить данные\n    - [x] Количество\n    - [ ] Цена\n+ Другой маркер\n\n\
         | Товар | Цена |\n|:---|---:|\n| Бумага \\| A4 | 12,5 |\n\n\
         ```rust\nfn total() -> f64 { 3.0 * 12.5 }\n```\n\n\
         Формула: $s = q \\cdot p$\n\n\
         <div align=\"center\">Разметка HTML</div>\n\n\
         Вывод\n=====\n\nТекст без перевода строки в конце",
    )
}

/// Разделы с текстом, списком задач, таблицей и кодом.
pub fn load(size: usize) -> Vec<u8> {
    let mut prose = Prose::new();
    let mut text = String::with_capacity(size + 4096);
    let mut section = 0;
    while text.len() < size {
        section += 1;
        text.push_str(&format!("## Раздел {section}\n\n{}.\n\n", prose.words(60)));
        for done in [" ", "x"] {
            text.push_str(&format!("- [{done}] {}\n", prose.words(6)));
        }
        text.push_str(&format!(
            "\n| Показатель | Значение |\n|---|---:|\n| {} | {section} |\n\n",
            prose.words(2)
        ));
        text.push_str(&format!(
            "```rust\nlet total = {section} * 12;\n```\n\n**{}.** {}.\n\n",
            prose.words(3),
            prose.words(40)
        ));
    }
    text.into_bytes()
}
