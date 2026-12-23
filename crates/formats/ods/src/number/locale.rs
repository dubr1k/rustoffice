//! Языки, которыми Excel помечает даты и валюты.

const KNOWN: [(u32, &str, &str); 24] = [
    (0x0409, "en", "US"),
    (0x0809, "en", "GB"),
    (0x0419, "ru", "RU"),
    (0x0422, "uk", "UA"),
    (0x0423, "be", "BY"),
    (0x043F, "kk", "KZ"),
    (0x0407, "de", "DE"),
    (0x0807, "de", "CH"),
    (0x0C07, "de", "AT"),
    (0x040C, "fr", "FR"),
    (0x0410, "it", "IT"),
    (0x0C0A, "es", "ES"),
    (0x0816, "pt", "PT"),
    (0x0416, "pt", "BR"),
    (0x0413, "nl", "NL"),
    (0x0415, "pl", "PL"),
    (0x0405, "cs", "CZ"),
    (0x041D, "sv", "SE"),
    (0x0414, "nb", "NO"),
    (0x041F, "tr", "TR"),
    (0x0411, "ja", "JP"),
    (0x0804, "zh", "CN"),
    (0x0412, "ko", "KR"),
    (0x040D, "he", "IL"),
];

/// Язык и страна по номеру Windows. Старшие разряды номера задают календарь.
pub(super) fn of_number(number: u32) -> Option<(&'static str, &'static str)> {
    let known = KNOWN.iter().find(|(own, ..)| *own == number & 0xFFFF);
    known.map(|(_, language, country)| (*language, *country))
}

pub(super) fn number(language: &str, country: Option<&str>) -> Option<u32> {
    let mut known = KNOWN.iter().filter(|(_, own, _)| *own == language);
    let first = known.clone().next();
    let exact = known.find(|(.., own)| Some(*own) == country);
    exact.or(first).map(|(number, ..)| *number)
}
