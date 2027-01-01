use ro_encryption::EncryptionError;
use ro_i18n::{Language, Localize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XlsError {
    NotXls,
    /// Книга Excel 5.0, 95 или старше.
    Old,
    /// Книга открывается только с паролем.
    Locked,
    /// Способ защиты программа не знает.
    Encryption(EncryptionError),
    TooLarge,
    /// На листе с этим именем есть данные за краем старого листа.
    TooWide(String),
    /// Сценарий не укладывается в одну запись BIFF8.
    Scenario,
    Protection,
    /// Записанная книга прочиталась иначе.
    Unverified,
    /// Проект VBA не записался.
    Macros,
}

impl Localize for XlsError {
    fn localize(&self, language: Language) -> String {
        let text = match self {
            Self::NotXls => language.pick(
                "книга Excel 97–2003 повреждена",
                "the Excel 97–2003 workbook is damaged",
            ),
            Self::Old => language.pick(
                "книга сохранена в Excel 95 или старше, такие версии не поддержаны",
                "the workbook was saved by Excel 95 or earlier, those versions are not supported",
            ),
            Self::Locked => language.pick(
                "книга защищена паролем",
                "the workbook is protected with a password",
            ),
            Self::Encryption(error) => return error.localize(language),
            Self::TooWide(sheet) => {
                return match language {
                    Language::Russian => format!(
                        "на листе «{sheet}» есть данные за 65 536-й строкой или 256-м столбцом, Excel 97–2003 их не хранит"
                    ),
                    Language::English => format!(
                        "the sheet “{sheet}” has data beyond row 65,536 or column 256, Excel 97–2003 cannot store it"
                    ),
                };
            }
            Self::Macros => language.pick(
                "проект VBA не записался, файл не сохранён",
                "the VBA project was not written, the file was not saved",
            ),
            Self::Scenario => language.pick(
                "сценарий с такими значениями или адресами не помещается в XLS. Сохраните книгу в XLSX",
                "the scenario values or addresses cannot be saved in XLS. Save the workbook as XLSX",
            ),
            Self::Protection => language.pick(
                "не удалось сохранить ограничения на правку книги или листа в XLS. Сохраните книгу в XLSX",
                "workbook or sheet editing restrictions cannot be preserved in XLS. Save the workbook as XLSX",
            ),
            Self::Unverified => language.pick(
                "записанная книга прочиталась не так, как исходная",
                "the written workbook does not read back the same",
            ),
            Self::TooLarge => language.pick(
                "в книге слишком много ячеек",
                "the workbook has too many cells",
            ),
        };
        text.to_owned()
    }
}

impl std::fmt::Display for XlsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.localize(Language::English))
    }
}

impl std::error::Error for XlsError {}
