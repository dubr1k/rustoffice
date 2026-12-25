//! Отчёт о пометках в одном текстовом файле UTF-8.
//! Не копируем текст страницы, вложения, содержимое полей или исходные словари.

use ro_i18n::{Language, Phrase, tr};
use ro_pdf::{Annotation, AnnotationKind, Document};
use ro_pdf_format::{PdfError, PdfFile};
use ro_tasks::Cancel;

use crate::{ExportError, Exported, Order, Outcome, Progress, booklet};

fn kind(mark: AnnotationKind, language: Language) -> &'static str {
    match mark {
        AnnotationKind::Highlight => language.pick("Выделение цветом", "Highlight"),
        AnnotationKind::Rectangle => language.pick("Рамка", "Rectangle"),
        AnnotationKind::Note => language.pick("Заметка", "Note"),
        AnnotationKind::Underline => language.pick("Подчёркивание", "Underline"),
        AnnotationKind::Strikeout => language.pick("Зачёркивание", "Strikeout"),
        AnnotationKind::TextBox => language.pick("Надпись", "Text box"),
        AnnotationKind::Ink => language.pick("Рисунок пером", "Pen drawing"),
        AnnotationKind::Stamp => language.pick("Изображение или штамп", "Image or stamp"),
        AnnotationKind::Redaction | AnnotationKind::Other => language.pick("Пометка", "Annotation"),
    }
}

// Не даём тексту из файла управлять терминалом или менять порядок символов
// в служебных строках отчёта. Многострочные комментарии выводим с отступом.
fn clean(line: &str) -> String {
    line.trim()
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                ' '
            } else {
                ch
            }
        })
        .collect()
}

fn entry(report: &mut String, number: usize, mark: &Annotation, language: Language) {
    let title = kind(mark.kind, language);
    let mut author = clean(&mark.author);
    if author.trim().is_empty() {
        author = language.pick("не указан", "unspecified").to_owned();
    }
    let area = mark.rect;
    let (x, y, w, h) = (area.x, area.y, area.width, area.height);
    report.push_str(&tr!(language,
        "\n{number}. {title}\n   Автор — {author}\n   Слева {x:.1}, сверху {y:.1}, размер {w:.1} × {h:.1} пт\n",
        "\n{number}. {title}\n   Author — {author}\n   Left {x:.1}, top {y:.1}, size {w:.1} × {h:.1} pt\n"
    ));
    if mark.contents.trim().is_empty() {
        report.push_str(language.pick("   Без текста\n", "   No text\n"));
    } else {
        for line in mark.contents.trim().lines() {
            report.push_str("   │ ");
            report.push_str(&clean(line));
            report.push('\n');
        }
    }
}

pub(super) fn report(
    file: &PdfFile,
    document: &Document,
    order: &Order,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Outcome, ExportError> {
    cancel.check()?;
    let selected = booklet::chosen(order.pages.as_ref(), document.pages.len())?;
    let language = order.language;
    let mut report = String::new();
    let mut count = 0;
    let mut skipped = false;
    for (index, &number) in selected.iter().enumerate() {
        cancel.check()?;
        progress(index, selected.len());
        cancel.check()?;
        let page = &document.pages[number];
        if page
            .annotations
            .iter()
            .any(|mark| mark.kind == AnnotationKind::Redaction)
        {
            return Err(ExportError::PdfText(Phrase::new(
                "На выбранных страницах есть отметки удаления. Сначала примените их в отдельной копии и создайте отчёт из неё",
                "The selected pages contain pending redactions. Apply them to a separate copy before exporting its annotations",
            )));
        }
        let mut marks = file
            .reportable_annotations(page)
            .map_err(|error| match error {
                PdfError::Unsupported(reason) => ExportError::PdfText(reason),
                other => ExportError::Pdf(other),
            })?;
        skipped |= marks.len() != page.annotations.len();
        if marks.is_empty() {
            continue;
        }
        marks.sort_by(|a, b| {
            a.rect
                .y
                .total_cmp(&b.rect.y)
                .then(a.rect.x.total_cmp(&b.rect.x))
        });
        let page = number + 1;
        report.push_str(&tr!(language, "\nСтраница {page}\n", "\nPage {page}\n"));
        for mark in marks {
            cancel.check()?;
            count += 1;
            entry(&mut report, count, mark, language);
        }
    }
    cancel.check()?;
    if count == 0 {
        return Err(ExportError::PdfText(Phrase::new(
            "На выбранных страницах нет видимых пометок для отчёта",
            "The selected pages have no visible annotations to report",
        )));
    }
    let heading = tr!(
        language,
        "Пометки PDF · {count}\n",
        "PDF annotations · {count}\n"
    );
    report.insert_str(0, &heading);
    let mut outcome = Outcome::default();
    outcome.files.push(Exported {
        page: None,
        bytes: report.into_bytes(),
    });
    if skipped {
        outcome.notes.push(Phrase::new(
            "Скрытые пометки и пометки за границами страницы исключены",
            "Hidden annotations and annotations outside page bounds were omitted",
        ));
    }
    Ok(outcome)
}
