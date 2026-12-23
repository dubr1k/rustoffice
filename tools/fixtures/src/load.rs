//! Большие документы для измерений. В Git они не хранятся: генератор каждый
//! раз даёт одни и те же байты.

use ro_documents::DocumentKind;
use ro_i18n::Language;

use crate::{excel, latex, markdown, pdf, powerpoint, word};

pub const PAGES: usize = 100;
pub const CELLS: usize = 100_000;
pub const SHAPES: usize = 200;
/// Исходник Markdown и LaTeX занимает не меньше мебибайта.
pub const SOURCE: usize = 1 << 20;

const WORDS: [&str; 24] = [
    "отчёт",
    "накладная",
    "склад",
    "поставка",
    "месяц",
    "количество",
    "цена",
    "бумага",
    "договор",
    "проверка",
    "согласование",
    "итог",
    "таблица",
    "отдел",
    "снабжение",
    "срок",
    "заявка",
    "оплата",
    "счёт",
    "остаток",
    "сверка",
    "доставка",
    "архив",
    "решение",
];

/// Повторяемая последовательность слов вместо настоящего текста.
pub(crate) struct Prose(u32);

impl Prose {
    pub(crate) fn new() -> Self {
        Self(7)
    }

    fn next(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (self.0 >> 16) as usize % limit
    }

    pub(crate) fn words(&mut self, count: usize) -> String {
        let words: Vec<&str> = (0..count).map(|_| WORDS[self.next(WORDS.len())]).collect();
        words.join(" ")
    }
}

/// Имена файлов по видам документов.
pub const NAMES: [(DocumentKind, &str); 6] = [
    (DocumentKind::Writer, "load.docx"),
    (DocumentKind::Sheets, "load.xlsx"),
    (DocumentKind::Slides, "load.pptx"),
    (DocumentKind::Markdown, "load.md"),
    (DocumentKind::Latex, "load.tex"),
    (DocumentKind::Pdf, "load.pdf"),
];

pub fn documents() -> Vec<(DocumentKind, &'static str, Vec<u8>)> {
    let language = Language::Russian;
    let bytes = |kind| match kind {
        DocumentKind::Writer => word::load(language, PAGES),
        DocumentKind::Sheets => excel::load(language, CELLS),
        DocumentKind::Slides => powerpoint::load(language, SHAPES),
        DocumentKind::Markdown => markdown::load(SOURCE),
        DocumentKind::Latex => latex::load(SOURCE),
        DocumentKind::Pdf => pdf::load(PAGES),
    };
    NAMES.map(|(kind, name)| (kind, name, bytes(kind))).into()
}
