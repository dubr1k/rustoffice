//! Состав документа: порядок, поворот, удаление и вставка страниц.

use std::ops::Range;
use std::sync::Arc;

use ro_i18n::Phrase;

use crate::{
    AnnotationId, Document, EditError, Import, Operation, Page, PageSource, PdfTransaction,
    Selection,
};

impl Import {
    /// Номера с нуля в порядке вставки. Форма принадлежит каталогу исходника,
    /// а не странице: перенос Widget без неё создавал бы неработающие поля.
    pub fn check_pages(&self, selected: &[usize]) -> Result<(), EditError> {
        if selected.is_empty() || selected.len() > self.pages.len() {
            return Err(EditError::InvalidImport);
        }
        let mut seen = std::collections::HashSet::with_capacity(selected.len());
        for &index in selected {
            let page = self.pages.get(index).ok_or(EditError::InvalidImport)?;
            if !seen.insert(index) {
                return Err(EditError::InvalidImport);
            }
            if page.has_form_data || !page.widgets.is_empty() {
                return Err(EditError::ImportForm(index + 1));
            }
        }
        Ok(())
    }
}

/// Лист A4 в пунктах.
const A4: (f32, f32) = (595.0, 842.0);

impl Document {
    fn check(&self, pages: &Range<usize>) -> Result<(), EditError> {
        match pages.is_empty() || pages.end > self.pages.len() {
            true => Err(EditError::UnknownPage(pages.start.max(self.pages.len()))),
            false => Ok(()),
        }
    }

    /// Поворачивает страницы по часовой стрелке на число четвертей.
    pub fn turn_pages(
        &self,
        pages: Range<usize>,
        quarters: u8,
    ) -> Result<PdfTransaction, EditError> {
        self.check(&pages)?;
        let turn = |page| Operation::TurnPage { page, quarters };
        let label = Phrase::new("Поворот страниц", "Rotate pages");
        let edit = PdfTransaction::new(label, pages.clone().map(turn).collect());
        Ok(edit.select(Selection::of_pages(pages)))
    }

    /// Переставляет страницы подряд. `to` — новое место первой из них.
    pub fn move_pages(&self, pages: Range<usize>, to: usize) -> Result<PdfTransaction, EditError> {
        self.check(&pages)?;
        let count = pages.len();
        let to = to.min(self.pages.len() - count);
        let shift = |at: usize| match to < pages.start {
            true => Operation::MovePage {
                from: pages.start + at,
                to: to + at,
            },
            false => Operation::MovePage {
                from: pages.start,
                to: to + count - 1,
            },
        };
        let shifts = (0..count).filter(|_| to != pages.start).map(shift);
        let label = Phrase::new("Перестановка страниц", "Move pages");
        let edit = PdfTransaction::new(label, shifts.collect());
        Ok(edit.select(Selection::of_pages(to..to + count)))
    }

    pub fn remove_pages(&self, pages: Range<usize>) -> Result<PdfTransaction, EditError> {
        self.check(&pages)?;
        if pages.len() == self.pages.len() {
            return Err(EditError::LastPage);
        }
        let remove = |_| Operation::RemovePage { at: pages.start };
        let label = Phrase::new("Удаление страниц", "Delete pages");
        let edit = PdfTransaction::new(label, pages.clone().map(remove).collect());
        let left = self.pages.len() - pages.len();
        let next = pages.start.min(left - 1);
        Ok(edit.select(Selection::of_pages(next..next + 1)))
    }

    /// Оставляет только перечисленные страницы в указанном порядке.
    pub fn keep_pages(&self, pages: &[usize]) -> Result<PdfTransaction, EditError> {
        if pages.is_empty() {
            return Err(EditError::LastPage);
        }
        let kept: std::collections::BTreeSet<usize> = pages.iter().copied().collect();
        let mut order: Vec<usize> = (0..self.pages.len()).collect();
        let mut operations = Vec::new();
        for at in (0..order.len()).rev().filter(|at| !kept.contains(at)) {
            order.remove(at);
            operations.push(Operation::RemovePage { at });
        }
        for (to, page) in pages.iter().enumerate() {
            let mut rest = order.iter().skip(to);
            // Неизвестная страница и повтор уже выбранной дают ошибку.
            let from = rest.position(|known| known == page);
            let from = to + from.ok_or(EditError::UnknownPage(*page))?;
            if from != to {
                let page = order.remove(from);
                order.insert(to, page);
                operations.push(Operation::MovePage { from, to });
            }
        }
        let label = Phrase::new("Отбор страниц", "Keep pages");
        let edit = PdfTransaction::new(label, operations);
        Ok(edit.select(Selection::of_pages(0..1)))
    }

    /// Вставляет пустую страницу на место `at`. Без размера берётся размер
    /// соседней.
    pub fn add_page(
        &self,
        at: usize,
        size: Option<(f32, f32)>,
    ) -> Result<PdfTransaction, EditError> {
        let near = self.pages.get(at.saturating_sub(1));
        let near = near.map_or(A4, |page| (page.width, page.height));
        let (width, height) = size.unwrap_or(near);
        let sides = 3.0..=14_400.0;
        if !sides.contains(&width) || !sides.contains(&height) {
            return Err(EditError::InvalidSize);
        }
        let label = Phrase::new("Пустая страница", "Blank page");
        Ok(self.insert(label, at, vec![Page::blank(width, height)]))
    }

    /// Вставляет страницы других файлов на место `at`.
    pub fn import_pages(
        &self,
        at: usize,
        sources: &[(Arc<Import>, Vec<usize>)],
    ) -> Result<PdfTransaction, EditError> {
        let mut total = self.pages.len();
        for (source, selected) in sources {
            source.check_pages(selected)?;
            total = total.saturating_add(selected.len());
            if total > crate::operation::MAX_PAGES {
                return Err(EditError::TooManyPages);
            }
        }
        let mut next = self.next_annotation().0;
        let mut output = Vec::new();
        let pages = sources
            .iter()
            .flat_map(|(source, pages)| pages.iter().map(move |index| (source, index)));
        for (source, index) in pages {
            let page = source.pages.get(*index);
            let mut page = page.ok_or(EditError::UnknownPage(*index))?.clone();
            page.source = PageSource::Import(Arc::clone(source), *index);
            page.adopt_links(source);
            for annotation in &mut page.annotations {
                annotation.id = AnnotationId(next);
                next = next.saturating_add(1);
            }
            output.push(page);
        }
        if output.is_empty() {
            return Err(EditError::UnknownPage(0));
        }
        let label = Phrase::new("Вставка страниц", "Insert pages");
        Ok(self.insert(label, at, output))
    }

    /// Копии идут в порядке исходных страниц сразу после последней выбранной.
    /// Независимый источник нужен для правки текста и пометок только в копии.
    pub fn duplicate_pages(
        &self,
        selected: &[usize],
        bytes: &Arc<[u8]>,
        original: &[Page],
    ) -> Result<PdfTransaction, EditError> {
        let last = *selected.last().ok_or(EditError::InvalidImport)?;
        if last >= self.pages.len() || selected.windows(2).any(|p| p[0] >= p[1]) {
            return Err(EditError::InvalidImport);
        }
        if self.pages.len() + selected.len() > crate::operation::MAX_PAGES {
            return Err(EditError::TooManyPages);
        }
        let mut sources = std::collections::HashMap::new();
        let mut next = self.next_annotation().0;
        let mut copies = Vec::with_capacity(selected.len());
        for &index in selected {
            let sheet = &self.pages[index];
            if sheet.has_form_data || !sheet.widgets.is_empty() {
                return Err(EditError::ImportForm(index + 1));
            }
            let mut page = sheet.clone();
            let data = match &sheet.source {
                PageSource::File(i) => Some((None, *i, bytes, original)),
                PageSource::Import(file, i) => Some((
                    Some(Arc::as_ptr(file)),
                    *i,
                    &file.bytes,
                    file.pages.as_slice(),
                )),
                PageSource::Blank => None,
            };
            if let Some((key, number, bytes, pages)) = data {
                if number >= pages.len() {
                    return Err(EditError::InvalidImport);
                }
                let source = sources.entry(key).or_insert_with(|| {
                    Arc::new(Import {
                        bytes: Arc::clone(bytes),
                        pages: pages.to_vec(),
                    })
                });
                page.source = PageSource::Import(Arc::clone(source), number);
            }
            for annotation in &mut page.annotations {
                annotation.id = AnnotationId(next);
                next = next.checked_add(1).ok_or(EditError::InvalidImport)?;
            }
            copies.push(page);
        }
        let label = Phrase::new("Дублирование страниц", "Duplicate pages");
        Ok(self.insert(label, last + 1, copies))
    }

    fn insert(&self, label: Phrase, at: usize, pages: Vec<Page>) -> PdfTransaction {
        let at = at.min(self.pages.len());
        let selection = Selection::of_pages(at..at + pages.len());
        let insert = |(index, page)| Operation::InsertPage {
            at: at + index,
            page: Box::new(page),
        };
        let operations = pages.into_iter().enumerate().map(insert).collect();
        PdfTransaction::new(label, operations).select(selection)
    }
}
