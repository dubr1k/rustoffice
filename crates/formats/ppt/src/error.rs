use ro_encryption::EncryptionError;
use ro_i18n::{Language, Localize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PptError {
    Damaged,
    /// Презентация PowerPoint 95 или старше.
    Old,
    /// Презентация открывается только с паролем.
    Locked,
    /// Способ защиты программа не знает.
    Encryption(EncryptionError),
    /// Презентация больше, чем вмещает старый формат.
    TooLarge,
    ShowName,
    /// Записанное прочиталось иначе.
    Unverified,
    /// Проект VBA не записался.
    Macros,
}

impl Localize for PptError {
    fn localize(&self, language: Language) -> String {
        let text = match self {
            Self::Damaged => language.pick(
                "презентация PowerPoint 97–2003 повреждена",
                "the PowerPoint 97–2003 presentation is damaged",
            ),
            Self::Old => language.pick(
                "презентация сохранена в PowerPoint 95 или старше, такие версии не поддержаны",
                "the presentation was saved by PowerPoint 95 or earlier, those versions are not supported",
            ),
            Self::Locked => language.pick(
                "презентация защищена паролем",
                "the presentation is protected with a password",
            ),
            Self::ShowName => language.pick(
                "сократите название произвольного показа до 31 единицы UTF-16 или сохраните в PPTX",
                "shorten the custom show name to 31 UTF-16 units or save as PPTX",
            ),
            Self::TooLarge => language.pick(
                "презентация не помещается в формат PowerPoint 97–2003",
                "the presentation does not fit into the PowerPoint 97–2003 format",
            ),
            Self::Macros => language.pick(
                "проект VBA не записался, файл не сохранён",
                "the VBA project was not written, the file was not saved",
            ),
            Self::Unverified => language.pick(
                "записанная презентация не прошла проверку",
                "the written presentation did not pass verification",
            ),
            Self::Encryption(error) => return error.localize(language),
        };
        text.to_owned()
    }
}

impl std::fmt::Display for PptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.localize(Language::English))
    }
}

impl std::error::Error for PptError {}
