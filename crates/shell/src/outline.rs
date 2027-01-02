//! Структура документа для левой панели.

mod code;

use ro_calc::{Cell, CellKey, SheetId};
use ro_documents::OpenDocument;
use ro_i18n::{Language, tr};
use ro_sheets::SheetVisibility;
use ro_slides::SlideId;
use ro_writer::{ParagraphId, Position};

/// Место, к которому ведёт пункт структуры.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    Paragraph(ParagraphId),
    Sheet(SheetId),
    Cell(CellKey),
    Slide(SlideId),
    /// Смещение в исходнике Markdown или LaTeX.
    Offset(usize),
    Page(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutlineItem {
    /// Вложенность, 0 — верхний уровень.
    pub level: u8,
    pub text: String,
    pub jump: Jump,
    /// Пункт, в котором находится выделение.
    pub is_current: bool,
    /// Скрытый лист или слайд.
    pub is_hidden: bool,
}

impl OutlineItem {
    fn new(level: u8, text: impl Into<String>, jump: Jump) -> Self {
        Self {
            level,
            text: text.into(),
            jump,
            is_current: false,
            is_hidden: false,
        }
    }
}

pub fn outline(document: &OpenDocument, language: Language) -> Vec<OutlineItem> {
    match document {
        OpenDocument::Writer(opened) => {
            let (document, head) = (opened.session.model(), opened.session.selection().head);
            let place = |id| document.index_of(id).unwrap_or(0);
            let headings = document.outline().into_iter();
            let mut items: Vec<OutlineItem> = headings
                .map(|(level, id, text)| {
                    OutlineItem::new(level.saturating_sub(1), text, Jump::Paragraph(id))
                })
                .collect();
            let caret = place(head.paragraph);
            mark_last(
                &mut items,
                |jump| matches!(jump, Jump::Paragraph(id) if place(*id) <= caret),
            );
            items
        }
        OpenDocument::Sheets(opened) => {
            let (book, selection) = (opened.session.model(), opened.session.selection());
            let mut items = Vec::new();
            for sheet in book.book.sheets() {
                let layout = book.layout(sheet.id);
                items.push(OutlineItem {
                    is_current: sheet.id == selection.sheet,
                    is_hidden: layout
                        .is_some_and(|layout| layout.visibility != SheetVisibility::Visible),
                    ..OutlineItem::new(0, &sheet.name, Jump::Sheet(sheet.id))
                });
                for chart in layout.into_iter().flat_map(|layout| &layout.charts) {
                    let title = chart.chart.title.as_ref().unwrap_or(&chart.name);
                    let jump = match &chart.anchor {
                        ro_sheets::ChartAnchor::Cells { from, .. } => {
                            Jump::Cell(CellKey::new(sheet.id, from.cell))
                        }
                        _ => Jump::Sheet(sheet.id),
                    };
                    items.push(OutlineItem::new(1, title, jump));
                }
            }
            // Имена, которые Excel завёл для модели данных, он сам не показывает.
            let names = book.book.names().iter();
            let names = names.filter(|name| !name.name.starts_with("_xlcn."));
            items.extend(names.filter_map(|name| {
                let first = book.first_sheet()?;
                let (sheet, range) = book.parse_range(&name.source.replace('$', ""), first)?;
                let key = CellKey::new(sheet, range.start);
                Some(OutlineItem::new(
                    1,
                    format!("{} = {}", name.name, name.source),
                    Jump::Cell(key),
                ))
            }));
            items
        }
        OpenDocument::Slides(opened) => {
            let current = opened.session.selection().slide;
            let slides = opened.session.model().slides.iter().enumerate();
            slides
                .map(|(index, slide)| {
                    let title = slide.title();
                    let number = index + 1;
                    let text = match title.trim() {
                        "" => tr!(language, "{number}. Без заголовка", "{number}. Untitled"),
                        title => format!("{number}. {title}"),
                    };
                    OutlineItem {
                        is_current: slide.id == current,
                        is_hidden: slide.hidden,
                        ..OutlineItem::new(0, text, Jump::Slide(slide.id))
                    }
                })
                .collect()
        }
        OpenDocument::Markdown(opened) => {
            let head = opened.session.selection().head;
            if let ro_markdown::Syntax::Code(language) = opened.session.model().syntax() {
                let mut items = code::declarations(opened.session.model().text(), language);
                mark_last(
                    &mut items,
                    |jump| matches!(jump, Jump::Offset(at) if *at <= head),
                );
                return items;
            }
            let headings = ro_markdown::headings(opened.session.model()).into_iter();
            let mut items: Vec<OutlineItem> = headings
                .map(|block| {
                    let level = match block.kind {
                        ro_markdown::BlockKind::Heading(level) => level.saturating_sub(1),
                        _ => 0,
                    };
                    OutlineItem::new(level, block.text(), Jump::Offset(block.range.start))
                })
                .collect();
            mark_last(
                &mut items,
                |jump| matches!(jump, Jump::Offset(at) if *at <= head),
            );
            items
        }
        OpenDocument::Latex(opened) => {
            let head = opened.session.selection().head;
            let found = ro_latex::contents(opened.session.model().text());
            let top = found.sections.iter().map(|one| one.level).min();
            let sections = found.sections.iter().map(|one| {
                let level = one.level - top.unwrap_or(0);
                OutlineItem::new(level, &one.title, Jump::Offset(one.range.start))
            });
            // В списке литературы разделов нет, вместо них источники.
            let entries = found.entries.iter().filter(|_| found.sections.is_empty());
            let entries =
                entries.map(|one| OutlineItem::new(0, &one.name, Jump::Offset(one.range.start)));
            let mut items: Vec<OutlineItem> = sections.chain(entries).collect();
            mark_last(
                &mut items,
                |jump| matches!(jump, Jump::Offset(at) if *at <= head),
            );
            items
        }
        OpenDocument::Pdf(opened) => {
            let current = opened.session.selection().page;
            let pages = opened.session.model().pages.iter().enumerate();
            pages
                .map(|(index, page)| {
                    let number = index + 1;
                    let mut text = tr!(language, "Страница {number}", "Page {number}");
                    let notes = page.annotations.len();
                    if notes > 0 {
                        text += &tr!(language, " · пометок: {notes}", " · notes: {notes}");
                    }
                    OutlineItem {
                        is_current: index == current,
                        ..OutlineItem::new(0, text, Jump::Page(index))
                    }
                })
                .collect()
        }
    }
}

fn mark_last(items: &mut [OutlineItem], is_before: impl Fn(&Jump) -> bool) {
    let found = items.iter_mut().rev().find(|item| is_before(&item.jump));
    if let Some(item) = found {
        item.is_current = true;
    }
}

/// Переносит выделение. Место из другого документа игнорируется.
pub fn jump(document: &mut OpenDocument, jump: Jump) {
    match (document, jump) {
        (OpenDocument::Writer(opened), Jump::Paragraph(id)) => {
            let position = opened.session.model().clamp(Position::new(id, 0));
            opened.session.select(ro_writer::Selection::caret(position));
        }
        (OpenDocument::Sheets(opened), Jump::Sheet(sheet)) => {
            if opened.session.selection().sheet != sheet {
                let key = CellKey::new(sheet, Cell::default());
                opened.session.select(ro_sheets::Selection::cell(key));
            }
        }
        (OpenDocument::Sheets(opened), Jump::Cell(key)) => {
            opened.session.select(ro_sheets::Selection::cell(key));
        }
        (OpenDocument::Slides(opened), Jump::Slide(slide)) => {
            opened.session.select(ro_slides::Selection::slide(slide));
        }
        (OpenDocument::Markdown(opened) | OpenDocument::Latex(opened), Jump::Offset(offset)) => {
            let offset = ro_text::floor(opened.session.model().text(), offset);
            opened.session.select(ro_markdown::Selection::caret(offset));
        }
        (OpenDocument::Pdf(opened), Jump::Page(page)) => {
            let page = page.min(opened.session.model().pages.len().saturating_sub(1));
            opened.session.select(ro_pdf::Selection {
                page,
                ..Default::default()
            });
        }
        _ => {}
    }
}
