//! Синтетические эталоны для проверок обмена.
//!
//! Содержимое придумано. Структура файлов записана здесь явно, а не создана
//! правками RustOffice, поэтому эталон проверяет чтение независимо от записи.
//! Каждый запуск даёт одни и те же байты.

mod archive;
mod excel;
mod latex;
pub mod load;
mod markdown;
mod pdf;
mod powerpoint;
mod requests;
mod word;

pub use word::equations;

use ro_i18n::Language;

/// Файл комплекта с путём от `fixtures/synthetic`.
pub struct Sample {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Небольшое изображение PNG для вставки в документы.
pub const PICTURE: &[u8] = include_bytes!("../assets/picture.png");

/// Пять документов месячного отчёта и имена их файлов.
pub fn report(language: Language) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("report.docx", word::report(language)),
        ("book.xlsx", excel::report(language)),
        ("deck.pptx", powerpoint::report(language)),
        ("plan.md", markdown::report(language)),
        ("invoice.pdf", pdf::report(language)),
    ]
}

pub fn samples() -> Vec<Sample> {
    let mut output = Vec::new();
    for language in Language::ALL {
        let folder = format!("monthly-report/{}", language.tag());
        let files = report(language);
        let request = requests::batch(language, &files);
        let files = files.into_iter().chain([("changes.json", request)]);
        output.extend(files.map(|(name, bytes)| Sample {
            path: format!("{folder}/{name}"),
            bytes,
        }));
    }
    let paged = word::w01();
    let damaged = paged[..paged.len() * 3 / 5].to_vec();
    let single = [
        ("W01.docx", paged),
        ("W02.docx", word::w02()),
        ("X01.xlsx", excel::x01()),
        ("X02.xlsx", excel::x02()),
        ("X03.xlsx", excel::x03()),
        ("X04.xlsx", excel::x04()),
        ("X05.xlsx", excel::x05()),
        ("P01.pptx", powerpoint::p01()),
        ("M01.md", markdown::m01()),
        ("F01.pdf", pdf::f01()),
        ("A01.docm", word::a01()),
        ("R01.docx", damaged),
    ];
    output.extend(single.map(|(name, bytes)| Sample {
        path: name.to_owned(),
        bytes,
    }));
    output
}
