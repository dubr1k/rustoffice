//! Страницы PDF. Адрес — `2` или `2:4`, пометка `a3`, строка `2/5`,
//! изображение страницы `2/i1`, закладка `b1`, ссылка `2/l1`, поле формы `f1`.

pub(crate) use content::check_content;
pub(crate) use pages::duplicate_pages;

use std::collections::HashSet;

use ro_documents::DocumentKind;
use ro_i18n::{Language, Phrase};
use ro_pdf::{
    Annotation, AnnotationId, AnnotationKind, Caption, Document, FieldId, OcrLayer, OcrWord, Page,
    Rect,
};
use serde_json::{Map, json};

mod bookmarks;
mod content;
mod doubts;
pub use doubts::find as ocr_doubts;
mod forms;
mod links;
mod marks;
mod pages;
mod recognition;
mod redaction;

use super::{message, parse_span, unsuitable};
use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{Change, CommandError, Edit, ErrorCode, Item, Overview};

fn sides(rect: &Rect) -> [f64; 4] {
    [rect.x, rect.y, rect.width, rect.height].map(|side| (f64::from(side) * 100.0).round() / 100.0)
}

fn kind_name(kind: AnnotationKind) -> &'static str {
    match kind {
        AnnotationKind::Highlight => "highlight",
        AnnotationKind::Rectangle => "rectangle",
        AnnotationKind::Note => "note",
        AnnotationKind::Underline => "underline",
        AnnotationKind::Strikeout => "strikeout",
        AnnotationKind::TextBox => "text",
        AnnotationKind::Ink => "ink",
        AnnotationKind::Stamp => "stamp",
        AnnotationKind::Redaction => "redaction",
        AnnotationKind::Other => "other",
    }
}

fn describe_annotation(page: usize, annotation: &Annotation) -> Item {
    Item::new(
        annotation.id.to_string(),
        "annotation",
        annotation.contents.clone(),
    )
    .with("page", page + 1)
    .with("shape", kind_name(annotation.kind))
    .with("author", annotation.author.clone())
    .with("rect", sides(&annotation.rect))
}

fn visit_page(
    document: &Document,
    index: usize,
    page: &Page,
    (language, seen): (Language, &mut HashSet<FieldId>),
    sink: &mut dyn FnMut(Item) -> bool,
) -> bool {
    let number = index + 1;
    let layers = page.ocr.iter().flat_map(|layer| &layer.words);
    let lines = page.text.iter().enumerate();
    // Номер удалённой строки свободен, остальные не сдвигаются.
    let mut lines = lines.filter(|(_, fragment)| !fragment.is_blank());
    lines.all(|(line, fragment)| {
        sink(
            Item::new(
                format!("{number}/{}", line + 1),
                "text",
                fragment.text.clone(),
            )
            .with("page", number)
            .with("rect", sides(&fragment.rect)),
        )
    }) && content::images(number, page).all(&mut *sink)
        && layers.enumerate().all(|(word, recognized)| {
            sink(
                Item::new(
                    format!("{number}/w{}", word + 1),
                    "recognized",
                    recognized.text.clone(),
                )
                .with("page", number)
                .with("rect", sides(&recognized.rect))
                .with("confidence", f64::from(recognized.confidence))
                .maybe("doubtful", recognized.is_doubtful().then_some(true)),
            )
        })
        && page
            .annotations
            .iter()
            .all(|annotation| sink(describe_annotation(index, annotation)))
        && forms::visit(document, page, language, seen, sink)
        && page
            .links
            .iter()
            .enumerate()
            .all(|(place, link)| sink(bookmarks::describe_link(document, index, place, link)))
}

/// Изображение в содержимом страницы или в пометке-штампе.
pub enum PdfImage<'a> {
    Content(usize),
    Stamp(&'a Annotation),
}

/// Адрес из read возвращает индекс страницы с нуля и конкретный объект.
pub fn pdf_image<'a>(
    document: &'a Document,
    at: &str,
) -> Result<(usize, PdfImage<'a>), CommandError> {
    if let Some(part) = content::part(document, at) {
        let (page, part) = part?;
        let ro_pdf::Part::Image(index) = part else {
            return Err(CommandError::unknown_address(at));
        };
        return Ok((page, PdfImage::Content(index)));
    }
    let (page, mark) = find_annotation(document, at)?;
    if mark.kind != AnnotationKind::Stamp {
        return Err(CommandError::unknown_address(at));
    }
    Ok((page, PdfImage::Stamp(mark)))
}

fn annotation(document: &Document, at: &str) -> Result<(usize, AnnotationId), CommandError> {
    find_annotation(document, at).map(|(page, mark)| (page, mark.id))
}

fn find_annotation<'a>(
    document: &'a Document,
    at: &str,
) -> Result<(usize, &'a Annotation), CommandError> {
    let id = at
        .strip_prefix('a')
        .and_then(|id| id.parse().ok())
        .map(AnnotationId);
    let mut pages = document.pages.iter().enumerate();
    pages
        .find_map(|(index, page)| {
            let mut known = page.annotations.iter();
            let found = known.find(|annotation| Some(annotation.id) == id)?;
            Some((index, found))
        })
        .ok_or_else(|| CommandError::unknown_address(at))
}

/// Распознанное слово: страница, слой и место в нём, все с нуля.
struct WordPlace {
    page: usize,
    layer: usize,
    word: usize,
    text: String,
}

/// Находит слово по адресу вида `1/w3`.
fn word(document: &Document, at: &str) -> Option<WordPlace> {
    let (page, number) = at.split_once("/w")?;
    let page = page_index(document, page.parse().ok()?).ok()?;
    let mut word = number.parse::<usize>().ok()?.checked_sub(1)?;
    for (layer, content) in document.pages[page].ocr.iter().enumerate() {
        match content.words.get(word) {
            Some(found) => {
                return Some(WordPlace {
                    page,
                    layer,
                    word,
                    text: found.text.clone(),
                });
            }
            None => word -= content.words.len(),
        }
    }
    None
}

/// Изображение не прочитали: этот вызов обходится без доступа к файлам.
fn no_files() -> CommandError {
    CommandError::new(
        ErrorCode::Unsupported,
        &Phrase::new(
            "изображение здесь недоступно: файлы не читаются",
            "the image is not available here: files are not read",
        ),
    )
}

fn page_index(document: &Document, page: usize) -> Result<usize, CommandError> {
    page.checked_sub(1)
        .filter(|index| *index < document.pages.len())
        .ok_or_else(|| CommandError::unknown_address(&page.to_string()))
}

fn rect([x, y, width, height]: [f32; 4]) -> Rect {
    Rect::new(x, y, width, height)
}

impl Surface for Document {
    fn visit(&self, language: Language, sink: &mut dyn FnMut(Item) -> bool) {
        let mut pages = self.pages.iter().enumerate();
        let mut seen = HashSet::new();
        let _ = pages
            .all(|(index, page)| visit_page(self, index, page, (language, &mut seen), sink))
            && self
                .bookmarks
                .iter()
                .all(|known| sink(bookmarks::describe(self, known)));
    }

    fn select(
        &self,
        at: &str,
        language: Language,
        sink: &mut dyn FnMut(Item) -> bool,
    ) -> Result<(), CommandError> {
        let unknown = || CommandError::unknown_address(at);
        if let Some(field) = forms::numbered(self, at) {
            sink(forms::describe(self, field, language));
            return Ok(());
        }
        let mut seen = HashSet::new();
        if let Some(id) = bookmarks::id(self, at) {
            let known = self.bookmark(id?).ok_or_else(unknown)?;
            sink(bookmarks::describe(self, known));
            return Ok(());
        }
        if at.starts_with('a') {
            let (page, id) = annotation(self, at)?;
            let mut known = self.pages[page].annotations.iter();
            sink(describe_annotation(
                page,
                known.find(|known| known.id == id).ok_or_else(unknown)?,
            ));
            return Ok(());
        }
        if let Some((page, _)) = at.split_once('/') {
            let index = page_index(self, page.parse().map_err(|_| unknown())?)?;
            let mut found = None;
            visit_page(
                self,
                index,
                &self.pages[index],
                (language, &mut seen),
                &mut |item| {
                    let is_wanted = item.at == at;
                    if is_wanted {
                        found = Some(item);
                    }
                    !is_wanted
                },
            );
            sink(found.ok_or_else(unknown)?);
            return Ok(());
        }
        let Some((first, last)) = parse_span(at) else {
            let field = forms::find(self, at).ok_or_else(unknown)?;
            sink(forms::describe(self, field, language));
            return Ok(());
        };
        let (first, last) = (page_index(self, first)?, page_index(self, last)?);
        let mut pages = self
            .pages
            .iter()
            .enumerate()
            .skip(first)
            .take(last - first + 1);
        let _ =
            pages.all(|(index, page)| visit_page(self, index, page, (language, &mut seen), sink));
        Ok(())
    }

    /// Текст и слова, которые задевает область. Без области — вся страница.
    fn selected(&self, selection: &ro_pdf::Selection) -> Vec<String> {
        if let Some(id) = selection.annotation {
            return vec![id.to_string()];
        }
        if let Some(part) = selection.part {
            let number = selection.page + 1;
            return vec![match part {
                ro_pdf::Part::Line(line) => format!("{number}/{}", line + 1),
                ro_pdf::Part::Image(image) => format!("{number}/i{}", image + 1),
            }];
        }
        let Some(page) = self.pages.get(selection.page) else {
            return Vec::new();
        };
        let number = selection.page + 1;
        let Some(region) = selection.region else {
            let pages = selection.pages().map(|page| (page + 1).to_string());
            return pages.collect();
        };
        let text = page.text.iter().enumerate();
        let text =
            text.filter(|(_, fragment)| !fragment.is_blank() && fragment.rect.intersects(&region));
        let words = page.ocr.iter().flat_map(|layer| &layer.words).enumerate();
        let words = words.filter(|(_, word)| word.rect.intersects(&region));
        text.map(|(index, _)| format!("{number}/{}", index + 1))
            .chain(words.map(|(index, _)| format!("{number}/w{}", index + 1)))
            .collect()
    }

    fn place(&self, at: &str) -> Option<ro_pdf::Selection> {
        if let Some((page, index)) = links::find(self, at) {
            return Some(ro_pdf::Selection {
                page,
                region: Some(self.pages[page].links[index].rect),
                ..Default::default()
            });
        }
        if let Some(found) = word(self, at) {
            let layer = &self.pages[found.page].ocr[found.layer];
            return Some(ro_pdf::Selection {
                page: found.page,
                region: Some(layer.words[found.word].rect),
                ..Default::default()
            });
        }
        if let Some(part) = content::part(self, at) {
            let (page, part) = part.ok()?;
            return Some(ro_pdf::Selection {
                page,
                region: self.pages[page].part_rect(part),
                ..Default::default()
            });
        }
        if let Ok((page, id)) = annotation(self, at) {
            return Some(ro_pdf::Selection {
                page,
                annotation: Some(id),
                ..Default::default()
            });
        }
        let page = page_index(self, parse_span(at)?.0).ok()?;
        Some(ro_pdf::Selection {
            page,
            ..Default::default()
        })
    }

    fn covers(&self, scope: &str, edit: &Edit) -> bool {
        if let Edit::AddPdfLink { page, .. } = edit {
            return scope == page.to_string();
        }
        if let Edit::SetPdfLink { at, .. } | Edit::Delete { at } = edit
            && let Some((page, _)) = links::find(self, at)
        {
            return scope == at || scope == (page + 1).to_string();
        }
        if let Edit::FillField { at, .. } = edit {
            let field = forms::find(self, at).map(|field| field.id);
            return field.is_some_and(|id| {
                scope == at || scope == id.to_string() || forms::is_on_page(self, id, scope)
            });
        }
        // Разрешение на одну строку не распространяется на соседние.
        if let Edit::SetParagraph { at, .. } = edit {
            return matches!(content::part(self, at), Some(Ok((page, ro_pdf::Part::Line(_)))) if scope == (page + 1).to_string());
        }
        let (Edit::SetText { at, .. }
        | Edit::Delete { at }
        | Edit::AddPageLabels { at, .. }
        | Edit::RotatePage { at, .. }
        | Edit::SetContent { at, .. }
        | Edit::SetAnnotation { at, .. }) = edit
        else {
            return false;
        };
        if let Some(Ok(pages)) = pages::span(self, at) {
            return pages.len() == 1 && scope == (pages.start + 1).to_string();
        }
        let page = match (word(self, at), content::part(self, at)) {
            (Some(place), _) => Some(place.page),
            (None, Some(part)) => part.ok().map(|(page, _)| page),
            (None, None) => annotation(self, at).ok().map(|(page, _)| page),
        };
        page.is_some_and(|page| scope == at || scope == (page + 1).to_string())
    }

    fn doubts(
        &self,
        before: &Self,
        edit: &Edit,
        change: &Change,
        language: Language,
    ) -> Vec<String> {
        let (Edit::SetText { at, .. }, Some(place)) = (edit, word(before, &change.at)) else {
            return Vec::new();
        };
        let known = &before.pages[place.page].ocr[place.layer].words[place.word];
        match *at == change.at && change.before != change.after {
            true => doubts::find(known, &change.after, language),
            false => Vec::new(),
        }
    }

    fn overview(&self, language: Language) -> Overview {
        let mut counts = Map::new();
        let annotations: usize = self.pages.iter().map(|page| page.annotations.len()).sum();
        counts.insert("pages".into(), self.pages.len().into());
        counts.insert("annotations".into(), annotations.into());
        counts.insert("bookmarks".into(), self.bookmarks.len().into());
        if !self.fields.is_empty() {
            counts.insert("fields".into(), self.fields.len().into());
        }
        let pages = self.pages.iter().enumerate().map(|(index, page)| {
            let text: String = page.plain_text().chars().take(80).collect();
            Item::new((index + 1).to_string(), "page", text)
                .with("size", json!([page.width, page.height]))
                .with(
                    "has_text",
                    page.text.iter().any(|line| !line.is_blank())
                        || page.ocr.iter().any(|layer| !layer.words.is_empty()),
                )
                .with(
                    "images",
                    page.shown_images()
                        .map(|(_, rect)| sides(rect))
                        .collect::<Vec<_>>(),
                )
                .maybe("rotation", (page.rotation != 0).then_some(page.rotation))
        });
        let marks = self.pages.iter().enumerate().flat_map(|(index, page)| {
            page.annotations
                .iter()
                .map(move |known| describe_annotation(index, known))
        });
        let fields = self.fields.iter();
        let fields = fields.map(|field| forms::describe(self, field, language));
        let bookmarks = self.bookmarks.iter();
        let bookmarks = bookmarks.map(|known| bookmarks::describe(self, known));
        Overview {
            counts,
            outline: pages.chain(marks).chain(fields).chain(bookmarks).collect(),
        }
    }

    fn edit(
        scratch: &mut Scratch<Self>,
        edit: &Edit,
        _: Language,
    ) -> Result<Vec<Change>, CommandError> {
        match edit {
            Edit::Annotate {
                page,
                shape,
                rect: sides,
                text,
                author,
                color,
                size,
            } => {
                let caption = Caption {
                    contents: text,
                    author,
                };
                let look = (color.as_deref(), *size);
                marks::annotate(scratch, *page, (*shape, *sides), caption, look)
            }
            Edit::Redact {
                page,
                rect: sides,
                matching_lines,
                white_fill,
            } => redaction::redact(
                scratch,
                *page,
                *sides,
                matching_lines.as_deref(),
                *white_fill,
            ),
            Edit::Draw {
                page,
                strokes,
                width,
                opacity,
                color,
                text,
                author,
            } => {
                let caption = Caption {
                    contents: text,
                    author,
                };
                marks::draw(
                    scratch,
                    *page,
                    strokes,
                    (color.as_deref(), *width, *opacity),
                    caption,
                )
            }
            Edit::SetAnnotation {
                at,
                color,
                size,
                rect: sides,
                image,
                picture,
            } => {
                let look = (color.as_deref(), *size);
                let picture = match image {
                    Some(_) => Some(picture.clone().ok_or_else(no_files)?),
                    None => None,
                };
                marks::change(scratch, at, look, sides.map(rect), picture)
            }
            Edit::AddImage {
                page,
                image,
                rect: sides,
                text,
                author,
                picture,
            } => {
                let index = page_index(scratch.model(), *page)?;
                let picture = picture.clone().ok_or_else(no_files)?;
                let area = sides.map(rect);
                let model = scratch.model();
                let edit = model.insert_picture(index, area, picture, text, author);
                scratch.commit(edit.map_err(|e| message(&e))?)?;
                let added = scratch.model().pages[index].annotations.last();
                Ok(vec![Change {
                    at: added.map(|known| known.id.to_string()).unwrap_or_default(),
                    after: if text.is_empty() { image } else { text }.clone(),
                    rect: added.map(|known| self::sides(&known.rect)),
                    ..Change::default()
                }])
            }
            Edit::SetText { at, text } if word(scratch.model(), at).is_some() => {
                let unknown = || CommandError::unknown_address(at);
                let place = word(scratch.model(), at).ok_or_else(unknown)?;
                let text = text.trim();
                if text.is_empty() || text.contains(char::is_whitespace) {
                    return Err(CommandError::invalid(&Phrase::new(
                        "распознанное слово заменяется одним словом",
                        "a recognized word is replaced with a single word",
                    )));
                }
                let edit = scratch
                    .model()
                    .correct_word(place.page, place.layer, place.word, text);
                let before = place.text.clone();
                scratch.commit(edit.map_err(|e| message(&e))?)?;
                Ok(vec![Change {
                    at: at.clone(),
                    before,
                    after: text.to_owned(),
                    ..Change::default()
                }])
            }
            Edit::AddBookmark {
                text,
                page,
                y,
                after,
                parent,
            } => {
                let (after, parent) = (after.as_deref(), parent.as_deref());
                bookmarks::add(scratch, text, (*page, *y), after, parent)
            }
            Edit::SetBookmark { at, page, y } => bookmarks::retarget(scratch, at, *page, *y),
            Edit::MoveBookmark { at, to } => bookmarks::shift(scratch, at, *to),
            Edit::SetText { at, text } if let Some(id) = bookmarks::id(scratch.model(), at) => {
                bookmarks::rename(scratch, id?, text)
            }
            Edit::Delete { at } if let Some(id) = bookmarks::id(scratch.model(), at) => {
                bookmarks::remove(scratch, id?)
            }
            Edit::SetParagraph {
                at,
                lines,
                column,
                next_column,
                text,
                width,
                font,
            } => content::paragraph(
                scratch,
                at,
                *lines,
                (*column, next_column.as_deref()),
                text,
                *width,
                *font,
            ),
            Edit::SetContent {
                at,
                color,
                size,
                rect: sides,
                image,
                picture,
            } => {
                let picture = match image {
                    Some(_) => Some(picture.clone().ok_or_else(no_files)?),
                    None => None,
                };
                let look = content::Look {
                    color: color.as_deref(),
                    size: *size,
                    rect: sides.map(rect),
                    picture,
                };
                content::set(scratch, at, look)
            }
            Edit::SetText { at, text } if let Some(part) = content::part(scratch.model(), at) => {
                content::set_text(scratch, at, part?, text)
            }
            Edit::Delete { at } if let Some(part) = content::part(scratch.model(), at) => {
                content::remove(scratch, at, part?)
            }
            Edit::SetText { at, text } => marks::set_text(scratch, at, text),
            Edit::FillField { at, value } => forms::fill(scratch, at, value),
            Edit::AddPdfLink {
                page,
                rect: area,
                url,
                to_page,
            } => links::add(scratch, *page, rect(*area), url.as_deref(), *to_page),
            Edit::SetPdfLink {
                at,
                rect: area,
                url,
                to_page,
            } => links::change(scratch, at, area.map(rect), url.as_deref(), *to_page),
            Edit::Delete { at } if at.contains("/l") => links::remove(scratch, at),
            Edit::AddPageLabels {
                at,
                renumber,
                top,
                align,
                edge_margin,
                side_margin,
                start,
                digits,
                prefix,
                suffix,
                numbering,
            } => pages::labels(
                scratch,
                at,
                *top,
                (align.as_deref(), *edge_margin, *side_margin),
                (*start, *digits),
                (prefix, suffix),
                (numbering.as_deref(), *renumber),
            ),
            Edit::RotatePage { at, degrees } => pages::rotate(scratch, at, *degrees),
            Edit::MovePage { at, to } => pages::shift(scratch, at, *to),
            Edit::KeepPages { pages } => pages::keep(scratch, pages),
            Edit::AddPage { to, size } => pages::add(scratch, *to, *size),
            Edit::ImportPages {
                pages, to, source, ..
            } => pages::import(scratch, source.as_ref(), pages.as_deref(), *to),
            Edit::Delete { at } if let Some(range) = pages::span(scratch.model(), at) => {
                pages::remove(scratch, range?)
            }
            Edit::Delete { at } => {
                let (page, id) = annotation(scratch.model(), at)?;
                let before = contents(scratch.model(), page, id);
                let edit = scratch.model().remove_annotation(page, id);
                scratch.commit(edit.map_err(|e| message(&e))?)?;
                Ok(vec![Change {
                    at: at.clone(),
                    before,
                    after: String::new(),
                    ..Change::default()
                }])
            }
            Edit::AddTextLayer {
                page,
                rect: sides,
                language,
                words,
            } => {
                let index = page_index(scratch.model(), *page)?;
                let region = scratch.model().ocr_region(index, rect(*sides));
                let layer = OcrLayer {
                    region: region.map_err(|e| message(&e))?,
                    language: language.clone(),
                    words: words
                        .iter()
                        .map(|word| OcrWord {
                            text: word.text.clone(),
                            rect: rect(word.rect),
                            confidence: word.confidence,
                            corrected: false,
                            line: word.line,
                        })
                        .collect(),
                    turns: scratch.model().pages[index].turns,
                };
                let known = scratch.model().pages[index].ocr.iter();
                let lines = lines(*page, &layer, known.map(|layer| layer.words.len()).sum());
                let edit = scratch.model().accept_ocr(index, layer);
                scratch.commit(edit.map_err(|e| message(&e))?)?;
                Ok(lines)
            }
            Edit::Recognize { layers, .. } => recognition::accept(scratch, layers),
            other => Err(unsuitable(other, DocumentKind::Pdf.name())),
        }
    }
}

/// Строки слоя с адресом первого слова и местом на странице. По адресу
/// исправляют ошибку, по месту выделяют строку. Свой слой читается и после записи.
fn lines(page: usize, layer: &OcrLayer, known: usize) -> Vec<Change> {
    let mut output = Vec::new();
    let mut first = known + 1;
    for line in layer.words.chunk_by(|a, b| a.line == b.line) {
        let text: Vec<&str> = line.iter().map(|word| word.text.as_str()).collect();
        let rect = line.iter().map(|word| word.rect);
        output.push(Change {
            at: format!("{page}/w{first}"),
            after: text.join(" "),
            rect: rect
                .reduce(|all, rect| all.union(&rect))
                .map(|rect| sides(&rect)),
            ..Change::default()
        });
        first += line.len();
    }
    output
}

fn contents(document: &Document, page: usize, id: AnnotationId) -> String {
    let mut known = document.pages[page].annotations.iter();
    known
        .find(|annotation| annotation.id == id)
        .map(|annotation| annotation.contents.clone())
        .unwrap_or_default()
}
