//! Состояние подписей файла. Подпись только показывается: правка документа
//! делает её недействительной.

use ro_i18n::{Language, Phrase, tr};

/// Подходит ли подпись к данным, которые она подписала.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Integrity {
    Intact,
    /// Подписанная часть файла изменилась.
    Altered,
    /// Подпись не подходит к сертификату.
    Forged,
    Unknown(Phrase),
}

/// Какую часть файла подтверждает подпись.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    Whole,
    /// Файл дополняли после подписи.
    Extended,
    /// Внутри подписанной части есть пропуск, который мог скрыть правку.
    Broken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// Имя поля подписи.
    pub field: String,
    /// Имя из сертификата. Пустая строка — сертификат не прочитан.
    pub signer: String,
    pub organization: String,
    pub issuer: String,
    /// Срок действия сертификата, `ГГГГ-ММ-ДД`.
    pub valid_from: String,
    pub valid_until: String,
    pub is_self_signed: bool,
    /// Время в записи ISO 8601. Его называет сам подписавший.
    pub signed_at: String,
    pub reason: String,
    pub location: String,
    /// Это отметка времени на весь документ, а не подпись человека.
    pub is_timestamp: bool,
    pub integrity: Integrity,
    pub coverage: Coverage,
}

impl Signature {
    /// Подпись подтверждает весь файл в его нынешнем виде.
    pub fn is_sound(&self) -> bool {
        self.integrity == Integrity::Intact && self.coverage == Coverage::Whole
    }

    /// Имя для программ.
    pub fn state(&self) -> &'static str {
        match (&self.integrity, self.coverage) {
            (Integrity::Altered, _) => "altered",
            (Integrity::Forged, _) => "forged",
            (Integrity::Unknown(_), _) => "unknown",
            (Integrity::Intact, Coverage::Whole) => "intact",
            (Integrity::Intact, Coverage::Extended) => "extended",
            (Integrity::Intact, Coverage::Broken) => "partial",
        }
    }

    /// Вывод одной строкой.
    pub fn verdict(&self, language: Language) -> String {
        let text = match (&self.integrity, self.coverage) {
            (Integrity::Altered, _) => language.pick(
                "подписанные данные изменены",
                "the signed data has been changed",
            ),
            (Integrity::Forged, _) => language.pick(
                "подпись не подходит к сертификату",
                "the signature does not match the certificate",
            ),
            (Integrity::Unknown(reason), _) => {
                let reason = reason.get(language);
                return tr!(
                    language,
                    "подпись не проверена: {reason}",
                    "the signature was not checked: {reason}"
                );
            }
            (Integrity::Intact, Coverage::Whole) => language.pick(
                "после подписи файл не менялся",
                "the file has not changed since it was signed",
            ),
            (Integrity::Intact, Coverage::Extended) => language.pick(
                "после подписи файл дополняли: добавленное подпись не подтверждает",
                "the file was extended after signing: the signature does not cover the additions",
            ),
            (Integrity::Intact, Coverage::Broken) => language.pick(
                "подпись подтверждает не весь файл",
                "the signature does not cover the whole file",
            ),
        };
        text.to_owned()
    }
}
