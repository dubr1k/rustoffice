//! Номера языков Windows, которыми пользуются RTF и DOC.

/// Языки, для которых у программы есть правила переноса и проверки, и самые
/// частые соседние.
const LANGUAGES: [(u16, &str); 16] = [
    (1049, "ru-RU"),
    (1033, "en-US"),
    (2057, "en-GB"),
    (1031, "de-DE"),
    (1036, "fr-FR"),
    (1034, "es-ES"),
    (3082, "es-ES"),
    (1040, "it-IT"),
    (1045, "pl-PL"),
    (1046, "pt-BR"),
    (2070, "pt-PT"),
    (1058, "uk-UA"),
    (1059, "be-BY"),
    (1087, "kk-KZ"),
    (1055, "tr-TR"),
    (2052, "zh-CN"),
];

/// Язык по номеру Windows.
pub fn tag(number: u16) -> Option<&'static str> {
    let known = LANGUAGES.iter().find(|(code, _)| *code == number);
    known.map(|(_, name)| *name)
}

/// Номер Windows для языка.
pub fn number(name: &str) -> Option<u16> {
    let known = LANGUAGES
        .iter()
        .find(|(_, known)| known.eq_ignore_ascii_case(name));
    known.map(|(code, _)| *code)
}
