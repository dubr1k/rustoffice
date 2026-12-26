//! Порядок, поворот, удаление и вставка страниц.

use std::ops::Range;
use std::sync::Arc;

use ro_documents::OpenDocument;
use ro_i18n::Phrase;
use ro_pdf::{Document, Import, Page};

use super::{message, page_index, parse_span};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, ErrorCode};

/// Сколько символов страницы попадает в описание изменения.
const EXCERPT: usize = 80;

type Changes = Result<Vec<Change>, CommandError>;

/// Страницы по адресу `2` или `2:4`. `None` — это адрес не страниц.
pub(super) fn span(document: &Document, at: &str) -> Option<Result<Range<usize>, CommandError>> {
    let (first, last) = parse_span(at)?;
    let index = |page| page_index(document, page);
    Some(index(first).and_then(|first| Ok(first..index(last)? + 1)))
}

fn pages(document: &Document, at: &str) -> Result<Range<usize>, CommandError> {
    span(document, at).unwrap_or_else(|| Err(CommandError::unknown_address(at)))
}

fn excerpt(page: &Page) -> String {
    page.plain_text().chars().take(EXCERPT).collect()
}

/// Место вставки. Без номера — конец документа.
fn place(document: &Document, to: Option<usize>) -> Result<usize, CommandError> {
    let count = document.pages.len();
    match to {
        None => Ok(count),
        Some(to) => to
            .checked_sub(1)
            .filter(|index| *index <= count)
            .ok_or_else(|| CommandError::unknown_address(&to.to_string())),
    }
}

pub(super) fn labels(
    scratch: &mut Scratch<Document>,
    at: &str,
    top: bool,
    (align, edge_margin, side_margin): (Option<&str>, Option<f32>, Option<f32>),
    (start, digits): (Option<u32>, Option<u8>),
    (prefix, suffix): (&str, &str),
    (numbering, renumber): (Option<&str>, bool),
) -> Changes {
    use ro_pdf::{Numbering, PageLabel};
    let range = pages(scratch.model(), at)?;
    let numbering = match numbering.unwrap_or("decimal") {
        "decimal" => Numbering::Decimal,
        "none" => Numbering::None,
        "roman_upper" => Numbering::RomanUpper,
        "roman_lower" => Numbering::RomanLower,
        "letters_upper" => Numbering::LettersUpper,
        "letters_lower" => Numbering::LettersLower,
        _ => {
            return Err(CommandError::invalid(&Phrase::new(
                "неизвестный формат нумерации PDF",
                "unknown PDF numbering format",
            )));
        }
    };
    if digits.is_some() && !matches!(numbering, Numbering::Decimal)
        || start.is_some() && matches!(numbering, Numbering::None)
    {
        return Err(CommandError::invalid(&Phrase::new(
            "digits относится к десятичным номерам, start требует нумерации",
            "digits needs decimal numbering and start requires a number",
        )));
    }
    let align = match align.unwrap_or("center") {
        "left" => std::fmt::Alignment::Left,
        "center" => std::fmt::Alignment::Center,
        "right" => std::fmt::Alignment::Right,
        _ => {
            return Err(CommandError::invalid(&Phrase::new(
                "для колонтитула укажите align left, center или right",
                "set header or footer alignment to left, center or right",
            )));
        }
    };
    let label = PageLabel {
        renumber,
        top,
        align,
        edge_margin,
        side_margin,
        start: start.unwrap_or(1),
        digits: digits.unwrap_or(1),
        prefix: prefix.to_owned(),
        suffix: suffix.to_owned(),
        numbering,
    };
    let edit = scratch
        .model()
        .add_page_labels(range, &label)
        .map_err(|e| message(&e))?;
    let changes = edit
        .operations
        .iter()
        .filter_map(|operation| {
            let (mark, before) = match operation {
                ro_pdf::Operation::AddAnnotation { annotation, .. } => (annotation, String::new()),
                ro_pdf::Operation::SetAnnotation { page, annotation } => (
                    annotation.as_ref(),
                    super::contents(scratch.model(), *page, annotation.id),
                ),
                _ => return None,
            };
            Some(Change {
                at: mark.id.to_string(),
                before,
                after: mark.contents.clone(),
                rect: Some(super::sides(&mark.rect)),
                ..Change::default()
            })
        })
        .collect();
    scratch.commit(edit)?;
    Ok(changes)
}

pub(super) fn rotate(scratch: &mut Scratch<Document>, at: &str, degrees: u16) -> Changes {
    let range = pages(scratch.model(), at)?;
    if degrees == 0 || degrees >= 360 || !degrees.is_multiple_of(90) {
        return Err(CommandError::invalid(&Phrase::new(
            "страница поворачивается на 90, 180 или 270 градусов по часовой стрелке",
            "a page is rotated by 90, 180 or 270 degrees clockwise",
        )));
    }
    let edit = scratch
        .model()
        .turn_pages(range.clone(), (degrees / 90) as u8);
    let rotation = |document: &Document| -> Vec<String> {
        let pages = document.pages[range.clone()].iter();
        pages.map(|page| page.rotation.to_string()).collect()
    };
    let before = rotation(scratch.model());
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    let after = rotation(scratch.model());
    let pairs = before.into_iter().zip(after).enumerate();
    Ok(pairs
        .map(|(index, (before, after))| Change {
            at: (range.start + index + 1).to_string(),
            before,
            after,
            ..Change::default()
        })
        .collect())
}

pub(super) fn shift(scratch: &mut Scratch<Document>, at: &str, to: usize) -> Changes {
    let range = pages(scratch.model(), at)?;
    let last = scratch.model().pages.len() - range.len();
    let to = to
        .checked_sub(1)
        .filter(|to| *to <= last)
        .ok_or_else(|| CommandError::unknown_address(&to.to_string()))?;
    let edit = scratch.model().move_pages(range.clone(), to);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(range
        .enumerate()
        .map(|(index, page)| Change {
            at: (to + index + 1).to_string(),
            before: (page + 1).to_string(),
            after: (to + index + 1).to_string(),
            ..Change::default()
        })
        .collect())
}

pub(super) fn remove(scratch: &mut Scratch<Document>, range: Range<usize>) -> Changes {
    let model = scratch.model();
    let changes = removed(model, range.clone());
    let edit = model.remove_pages(range);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(changes)
}

fn removed(document: &Document, pages: impl Iterator<Item = usize>) -> Vec<Change> {
    pages
        .filter_map(|index| {
            Some(Change {
                at: (index + 1).to_string(),
                before: excerpt(document.pages.get(index)?),
                ..Change::default()
            })
        })
        .collect()
}

/// Оставляет названные страницы в названном порядке.
pub(super) fn keep(scratch: &mut Scratch<Document>, wanted: &[usize]) -> Changes {
    let model = scratch.model();
    let kept = wanted.iter().map(|page| page_index(model, *page));
    let kept = kept.collect::<Result<Vec<usize>, _>>()?;
    let changes = removed(
        model,
        (0..model.pages.len()).filter(|page| !kept.contains(page)),
    );
    let edit = model.keep_pages(&kept);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(changes)
}

pub(super) fn add(
    scratch: &mut Scratch<Document>,
    to: Option<usize>,
    size: Option<[f32; 2]>,
) -> Changes {
    let at = place(scratch.model(), to)?;
    let size = size.map(|[width, height]| (width, height));
    let edit = scratch.model().add_page(at, size);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    let page = &scratch.model().pages[at];
    Ok(vec![Change {
        at: (at + 1).to_string(),
        after: format!("{} × {}", page.width, page.height),
        ..Change::default()
    }])
}

pub(super) fn import(
    scratch: &mut Scratch<Document>,
    source: Option<&Arc<Import>>,
    wanted: Option<&[usize]>,
    to: Option<usize>,
) -> Changes {
    let source = source.ok_or_else(|| {
        CommandError::new(
            ErrorCode::Unsupported,
            &Phrase::new(
                "страницы здесь недоступны: файлы не читаются",
                "the pages are not available here: files are not read",
            ),
        )
    })?;
    let count = source.pages.len();
    let wanted: Vec<usize> = match wanted {
        None => (0..count).collect(),
        // Проверка диапазона, повторений и интерактивных форм едина с окном.
        Some(wanted) => wanted
            .iter()
            .map(|page| {
                page.checked_sub(1)
                    .ok_or_else(|| message(&ro_pdf::EditError::InvalidImport))
            })
            .collect::<Result<Vec<_>, _>>()?,
    };
    let at = place(scratch.model(), to)?;
    let count = wanted.len();
    let edit = scratch
        .model()
        .import_pages(at, &[(Arc::clone(source), wanted)]);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(inserted(scratch.model(), at, count))
}

pub(crate) fn duplicate_pages(
    scratch: &mut Scratch<Document>,
    file: &ro_pdf_format::PdfFile,
    pages: &[usize],
) -> Changes {
    let Some(&at) = pages
        .last()
        .filter(|_| pages.windows(2).all(|p| p[0] < p[1]))
    else {
        return Err(CommandError::invalid(&Phrase::new(
            "укажите непустой список страниц по возрастанию без повторений",
            "list at least one page in strictly increasing order",
        )));
    };
    let model = scratch.model();
    let selected = pages
        .iter()
        .map(|&page| page_index(model, page))
        .collect::<Result<Vec<_>, _>>()?;
    let edit = file
        .duplicate_pages(model, &selected)
        .map_err(|e| message(&e))?;
    scratch.commit(edit)?;
    // Номер последнего оригинала с единицы равен индексу первой копии с нуля.
    Ok(inserted(scratch.model(), at, selected.len()))
}

fn inserted(model: &Document, at: usize, count: usize) -> Vec<Change> {
    model
        .pages
        .iter()
        .enumerate()
        .skip(at)
        .take(count)
        .map(|(index, page)| Change {
            at: (index + 1).to_string(),
            after: excerpt(page),
            ..Change::default()
        })
        .collect()
}

impl Edit {
    /// Берёт страницы из уже разрешённого и открытого файла.
    pub fn attach_pages(&mut self, document: &OpenDocument) -> Result<(), CommandError> {
        let (Self::ImportPages { source, .. }, OpenDocument::Pdf(opened)) = (self, document) else {
            return Err(CommandError::invalid(&Phrase::new(
                "страницы вставляются только из файла PDF",
                "pages are inserted from a PDF file only",
            )));
        };
        let model = opened.session.model();
        if let Some(reason) = &model.read_only {
            return Err(CommandError::new(ErrorCode::Unsupported, reason));
        }
        *source = Some(Arc::new(Import {
            bytes: Arc::clone(opened.file.bytes()),
            pages: model.pages.clone(),
        }));
        Ok(())
    }

    /// Меняет ли операция номера или поворот страниц PDF.
    pub fn moves_pages(&self) -> bool {
        match self {
            Self::RotatePage { .. }
            | Self::MovePage { .. }
            | Self::KeepPages { .. }
            | Self::DuplicatePages { .. }
            | Self::AddPage { .. }
            | Self::ImportPages { .. } => true,
            Self::Delete { at } => parse_span(at).is_some(),
            _ => false,
        }
    }
}
