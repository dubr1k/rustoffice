//! Названия, которые Excel для Mac использует в формате B2.
//! В составных арабских названиях между словами стоит неразрывный пробел.

use ro_i18n::Language;

use crate::datetime::{weekday_names, weekday_short_names};

const ARABIC_MONTHS: [&str; 12] = [
    "محرم",
    "صفر",
    "ربيع\u{a0}الأول",
    "ربيع\u{a0}الثاني",
    "جمادى\u{a0}الأولى",
    "جمادى\u{a0}الثانية",
    "رجب",
    "شعبان",
    "رمضان",
    "شوال",
    "ذو\u{a0}القعدة",
    "ذو\u{a0}الحجة",
];
const RUSSIAN_MONTHS: [&str; 12] = [
    "мухаррам",
    "сафар",
    "раби-уль-авваль",
    "раби-уль-ахир",
    "джумад-уль-авваль",
    "джумад-уль-ахир",
    "раджаб",
    "шаабан",
    "рамадан",
    "шавваль",
    "зуль-каада",
    "зуль-хиджжа",
];
const ENGLISH_MONTHS: [&str; 12] = [
    "Muharram",
    "Safar",
    "Rabiʻ I",
    "Rabiʻ II",
    "Jumada I",
    "Jumada II",
    "Rajab",
    "Shaʻban",
    "Ramadan",
    "Shawwal",
    "Dhuʻl-Qiʻdah",
    "Dhuʻl-Hijjah",
];
const ARABIC_DAYS: [&str; 7] = [
    "الأحد",
    "الإثنين",
    "الثلاثاء",
    "الأربعاء",
    "الخميس",
    "الجمعة",
    "السبت",
];
const ENGLISH_DAYS: [&str; 7] = [
    "AlAhad",
    "AlEthnien",
    "AthThulatha",
    "AlArbia'a",
    "AlKhamis",
    "AlJumaa",
    "AsSabt",
];

pub(super) fn month(index: usize, language: Option<Language>) -> &'static str {
    let names = match language {
        None => &ARABIC_MONTHS,
        Some(Language::Russian) => &RUSSIAN_MONTHS,
        Some(Language::English) => &ENGLISH_MONTHS,
    };
    names[index]
}

pub(super) fn weekday(index: usize, count: usize, language: Option<Language>) -> &'static str {
    match language {
        None => ARABIC_DAYS[index],
        Some(lang) if count == 3 => weekday_short_names(lang)[index],
        Some(Language::English) => ENGLISH_DAYS[index],
        Some(Language::Russian) => weekday_names(Language::Russian)[index],
    }
}
