use std::sync::Arc;

use ro_i18n::{Language, Localize, Phrase, localized_error, tr};
use ro_session::Model;

use crate::{
    Annotation, AnnotationId, Bookmark, BookmarkId, Document, FieldId, ImageEdit, LineEdit,
    OcrLayer, Page, Part, Selection,
};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Operation {
    AddAnnotation {
        page: usize,
        index: usize,
        annotation: Annotation,
    },
    RemoveAnnotation {
        page: usize,
        id: AnnotationId,
    },
    SetContents {
        page: usize,
        id: AnnotationId,
        contents: String,
    },
    /// Заменяет пометку с тем же номером.
    SetAnnotation {
        page: usize,
        annotation: Box<Annotation>,
    },
    AddOcr {
        page: usize,
        index: usize,
        layer: OcrLayer,
    },
    RemoveOcr {
        page: usize,
        index: usize,
    },
    SetOcrWord {
        page: usize,
        layer: usize,
        word: usize,
        text: String,
        corrected: bool,
    },
    InsertPage {
        at: usize,
        page: Box<Page>,
    },
    RemovePage {
        at: usize,
    },
    /// `to` — место страницы после перестановки.
    MovePage {
        from: usize,
        to: usize,
    },
    TurnPage {
        page: usize,
        /// Четверти по часовой стрелке.
        quarters: u8,
    },
    SetLinks {
        page: usize,
        links: Vec<crate::Link>,
    },
    SetBookmarks(Arc<[Bookmark]>),
    /// Сведения о файле целиком.
    SetProperties(Box<ro_properties::Properties>),
    SetField {
        id: FieldId,
        value: Vec<String>,
    },
    /// Удалять ли отмеченное при записи.
    SetRedacting {
        active: bool,
        white: bool,
    },
    /// Правка строки страницы. `None` — строка как в файле.
    SetLine {
        page: usize,
        line: usize,
        edit: Option<Box<LineEdit>>,
    },
    SetImage {
        page: usize,
        image: usize,
        edit: Option<Box<ImageEdit>>,
    },
}

/// Больше страниц документ не содержит.
pub(crate) const MAX_PAGES: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    UnknownPage(usize),
    UnknownAnnotation(AnnotationId),
    UnknownWord,
    InvalidOcrWord,
    InvalidConfidence,
    /// Область вне страницы или вырождена.
    InvalidRegion,
    /// Линий нет, их слишком много или толщина недопустима.
    InvalidDrawing,
    InvalidTextSize,
    InvalidLink(Phrase),
    InvalidLabel(Phrase),
    /// В шрифте надписи нет этого символа.
    NoSymbol(char),
    TextTooLong,
    /// В области уже есть текст, распознавание создало бы дубль.
    AlreadyHasText,
    /// На пустой странице нечего распознавать.
    BlankPage,
    /// Страница такого размера невозможна.
    InvalidSize,
    /// В документе должна остаться хотя бы одна страница.
    LastPage,
    TooManyPages,
    InvalidImport,
    ImportForm(usize),
    UnknownBookmark(BookmarkId),
    /// Закладка не может вести на ещё не сохранённую пустую страницу.
    BlankTarget,
    /// Дальше в эту сторону закладку не сдвинуть.
    NoRoom,
    TooManyBookmarks,
    /// Закладки файла повреждены, поэтому только показываются.
    BrokenBookmarks,
    UnknownField(FieldId),
    /// Поле не заполняется по этой причине.
    LockedField(Phrase),
    /// В поле помещается не больше стольких символов.
    LongField(usize),
    OneLineField,
    /// Поле принимает одно значение.
    SingleField,
    /// Такого варианта в списке нет.
    UnknownOption(String),
    /// Переключатель нельзя оставить без выбора.
    NeedsOption,
    /// На странице нет такой строки или изображения.
    UnknownPart(Part),
    /// Строка страницы не переносится.
    OneLine,
    InvalidLineSize,
    InvalidParagraph(Phrase),
    /// Изображений без текста нет.
    NoScans,
    /// Удалять нечего: отметок нет.
    NothingMarked,
    ReadOnly(Phrase),
    /// Пометка такого вида пока сохраняется без возможности правки.
    Unsupported(Phrase),
}

/// Пустые слова невозможно восстановить из поискового слоя, а управляющие
/// символы не имеют глифов и нарушают соответствие длин в указателе слов.
pub(crate) fn check_ocr_text(text: &str) -> Result<(), EditError> {
    if text.trim().is_empty() || text.contains(char::is_control) {
        return Err(EditError::InvalidOcrWord);
    }
    Ok(())
}

impl Localize for EditError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::UnknownPage(page) => {
                let page = page + 1;
                tr!(language, "нет страницы {page}", "no page {page}")
            }
            Self::UnknownAnnotation(id) => tr!(language, "нет пометки {id}", "no annotation {id}"),
            Self::UnknownWord => tr!(
                language,
                "нет распознанного слова с таким номером",
                "no recognized word with this number"
            ),
            Self::InvalidOcrWord => tr!(
                language,
                "введите непустой текст OCR без управляющих символов",
                "enter non-empty OCR text without control characters"
            ),
            Self::InvalidConfidence => tr!(
                language,
                "уверенность распознавания должна быть от 0 до 100",
                "OCR confidence must be between 0 and 100"
            ),
            Self::InvalidRegion => tr!(
                language,
                "область вне страницы или слишком мала",
                "the region is outside the page or too small"
            ),
            Self::InvalidDrawing => tr!(
                language,
                "проверьте точки рисунка, толщину линии от 0,25 до 40 пунктов и непрозрачность от 1 до 100%",
                "check drawing points, line width (0.25–40 points) and opacity (1–100%)"
            ),
            Self::InvalidLink(reason) | Self::InvalidLabel(reason) => {
                reason.get(language).to_owned()
            }
            Self::InvalidTextSize => tr!(
                language,
                "кегль надписи должен быть от 4 до 144 пунктов",
                "the text size must be from 4 to 144 points"
            ),
            Self::NoSymbol(symbol) => tr!(
                language,
                "в шрифте надписи нет символа «{symbol}»",
                "the text font has no “{symbol}” character"
            ),
            Self::TextTooLong => tr!(
                language,
                "текст не помещается на странице",
                "the text does not fit on the page"
            ),
            Self::AlreadyHasText => tr!(
                language,
                "в области уже есть текст, распознавание создаст дубль",
                "the region already has text, recognition would duplicate it"
            ),
            Self::BlankPage => tr!(
                language,
                "на пустой странице нечего распознавать",
                "a blank page has nothing to recognize"
            ),
            Self::InvalidSize => tr!(
                language,
                "сторона страницы должна быть от 3 до 14400 пунктов",
                "a page side must be from 3 to 14400 points"
            ),
            Self::LastPage => tr!(
                language,
                "в документе должна остаться хотя бы одна страница",
                "at least one page must stay in the document"
            ),
            Self::TooManyPages => tr!(
                language,
                "в документе не может быть больше {MAX_PAGES} страниц",
                "a document cannot have more than {MAX_PAGES} pages"
            ),
            Self::InvalidImport => tr!(
                language,
                "выберите существующие страницы источника без повторений",
                "select existing source pages without repetitions"
            ),
            Self::ImportForm(number) => tr!(
                language,
                "страница {number} связана с интерактивной формой. При вставке её поля потеряют связь с формой. Исключите эту страницу из диапазона",
                "page {number} belongs to an interactive form. Its fields would lose their connection to the form. Exclude this page from the range"
            ),
            Self::UnknownBookmark(id) => tr!(language, "нет закладки {id}", "no bookmark {id}"),
            Self::BlankTarget => tr!(
                language,
                "ссылку или закладку на новую пустую страницу можно добавить после сохранения файла",
                "a link or bookmark to a new blank page can be added after the file is saved"
            ),
            Self::NoRoom => tr!(
                language,
                "в эту сторону закладку не сдвинуть",
                "the bookmark cannot be moved in this direction"
            ),
            Self::TooManyBookmarks => tr!(
                language,
                "закладок слишком много или они вложены слишком глубоко",
                "there are too many bookmarks or they are nested too deeply"
            ),
            Self::BrokenBookmarks => tr!(
                language,
                "закладки файла повреждены, изменить их без потерь нельзя",
                "the bookmarks of the file are damaged and cannot be changed without losses"
            ),
            Self::UnknownField(id) => tr!(language, "нет поля {id}", "no field {id}"),
            Self::LockedField(reason) => {
                let reason = reason.get(language);
                tr!(
                    language,
                    "поле не заполняется: {reason}",
                    "the field cannot be filled in: {reason}"
                )
            }
            Self::LongField(limit) => tr!(
                language,
                "в поле помещается символов: {limit}",
                "the field takes at most this many characters: {limit}"
            ),
            Self::OneLineField => tr!(
                language,
                "в поле помещается только одна строка",
                "the field takes a single line"
            ),
            Self::SingleField => tr!(
                language,
                "поле принимает только одно значение",
                "the field takes a single value"
            ),
            Self::UnknownOption(value) => tr!(
                language,
                "в поле нет варианта «{value}»",
                "the field has no option “{value}”"
            ),
            Self::NeedsOption => tr!(
                language,
                "один из вариантов должен остаться выбранным",
                "one of the options must stay selected"
            ),
            Self::UnknownPart(Part::Line(line)) => {
                let line = line + 1;
                tr!(
                    language,
                    "на странице нет строки {line}",
                    "the page has no line {line}"
                )
            }
            Self::UnknownPart(Part::Image(image)) => {
                let image = image + 1;
                tr!(
                    language,
                    "на странице нет изображения {image}",
                    "the page has no image {image}"
                )
            }
            Self::OneLine => tr!(
                language,
                "строка страницы не переносится и не содержит управляющих символов",
                "a page line cannot contain line breaks or control characters"
            ),
            Self::NoScans => tr!(
                language,
                "изображений без текста не нашлось, распознавать нечего",
                "there are no images without text, nothing to recognize"
            ),
            Self::NothingMarked => tr!(
                language,
                "в документе нет отметок к удалению",
                "the document has no redaction marks"
            ),
            Self::InvalidParagraph(reason) => reason.get(language).to_owned(),
            Self::InvalidLineSize => tr!(
                language,
                "кегль строки должен быть от 1 до 1000 пунктов",
                "the line size must be from 1 to 1000 points"
            ),
            Self::ReadOnly(reason) => {
                let reason = reason.get(language);
                tr!(
                    language,
                    "файл открыт только для чтения: {reason}",
                    "the file is read-only: {reason}"
                )
            }
            Self::Unsupported(what) => {
                let what = what.get(language);
                tr!(
                    language,
                    "правка пока недоступна: {what}",
                    "editing is not available yet: {what}"
                )
            }
        }
    }
}

localized_error!(EditError);

impl Model for Document {
    type Operation = Operation;
    type Selection = Selection;
    type Error = EditError;

    fn apply(&mut self, operation: &Operation) -> Result<Operation, EditError> {
        if let Some(reason) = self.read_only {
            return Err(EditError::ReadOnly(reason));
        }
        match operation {
            Operation::AddAnnotation {
                page,
                index,
                annotation,
            } => {
                let target = self.page_mut(*page)?;
                if !annotation.rect.is_finite() || !annotation.rect.intersects(&target.bounds()) {
                    return Err(EditError::InvalidRegion);
                }
                let index = (*index).min(target.annotations.len());
                target.annotations.insert(index, annotation.clone());
                Ok(Operation::RemoveAnnotation {
                    page: *page,
                    id: annotation.id,
                })
            }
            Operation::RemoveAnnotation { page, id } => {
                let target = self.page_mut(*page)?;
                let index = target.position(*id)?;
                Ok(Operation::AddAnnotation {
                    page: *page,
                    index,
                    annotation: target.annotations.remove(index),
                })
            }
            Operation::SetContents { page, id, contents } => {
                let target = self.page_mut(*page)?;
                let index = target.position(*id)?;
                let slot = &mut target.annotations[index].contents;
                Ok(Operation::SetContents {
                    page: *page,
                    id: *id,
                    contents: std::mem::replace(slot, contents.clone()),
                })
            }
            Operation::SetAnnotation { page, annotation } => {
                let target = self.page_mut(*page)?;
                let index = target.position(annotation.id)?;
                if !annotation.rect.is_finite() || !annotation.rect.intersects(&target.bounds()) {
                    return Err(EditError::InvalidRegion);
                }
                let slot = &mut target.annotations[index];
                let before = std::mem::replace(slot, annotation.as_ref().clone());
                Ok(Operation::SetAnnotation {
                    page: *page,
                    annotation: Box::new(before),
                })
            }
            Operation::AddOcr { page, index, layer } => {
                let target = self.page_mut(*page)?;
                let valid = |rect: &crate::Rect| {
                    rect.is_finite()
                        && rect.width > 0.
                        && rect.height > 0.
                        && rect.intersects(&target.bounds())
                };
                if !valid(&layer.region) {
                    return Err(EditError::InvalidRegion);
                }
                for word in &layer.words {
                    check_ocr_text(&word.text)?;
                    if !valid(&word.rect) {
                        return Err(EditError::InvalidRegion);
                    }
                    if !(0.0..=100.0).contains(&word.confidence) {
                        return Err(EditError::InvalidConfidence);
                    }
                    if target.has_text_in(&word.rect) {
                        return Err(EditError::AlreadyHasText);
                    }
                }
                let index = (*index).min(target.ocr.len());
                target.ocr.insert(index, layer.clone());
                Ok(Operation::RemoveOcr { page: *page, index })
            }
            Operation::RemoveOcr { page, index } => {
                let target = self.page_mut(*page)?;
                if *index >= target.ocr.len() {
                    return Err(EditError::UnknownWord);
                }
                Ok(Operation::AddOcr {
                    page: *page,
                    index: *index,
                    layer: target.ocr.remove(*index),
                })
            }
            Operation::SetOcrWord {
                page,
                layer,
                word,
                text,
                corrected,
            } => {
                let target = self
                    .page_mut(*page)?
                    .ocr
                    .get_mut(*layer)
                    .and_then(|layer| layer.words.get_mut(*word))
                    .ok_or(EditError::UnknownWord)?;
                check_ocr_text(text)?;
                Ok(Operation::SetOcrWord {
                    page: *page,
                    layer: *layer,
                    word: *word,
                    text: std::mem::replace(&mut target.text, text.clone()),
                    corrected: std::mem::replace(&mut target.corrected, *corrected),
                })
            }
            Operation::InsertPage { at, page } => {
                if self.pages.len() >= MAX_PAGES {
                    return Err(EditError::TooManyPages);
                }
                let at = (*at).min(self.pages.len());
                self.pages.insert(at, page.as_ref().clone());
                Ok(Operation::RemovePage { at })
            }
            Operation::RemovePage { at } => {
                self.page(*at)?;
                if self.pages.len() == 1 {
                    return Err(EditError::LastPage);
                }
                let page = Box::new(self.pages.remove(*at));
                Ok(Operation::InsertPage { at: *at, page })
            }
            Operation::MovePage { from, to } => {
                self.page(*from)?;
                self.page(*to)?;
                let page = self.pages.remove(*from);
                self.pages.insert(*to, page);
                Ok(Operation::MovePage {
                    from: *to,
                    to: *from,
                })
            }
            Operation::SetBookmarks(bookmarks) => {
                if self.has_broken_bookmarks {
                    return Err(EditError::BrokenBookmarks);
                }
                let before = std::mem::replace(&mut self.bookmarks, Arc::clone(bookmarks));
                Ok(Operation::SetBookmarks(before))
            }
            Operation::SetProperties(properties) => {
                let before = std::mem::replace(&mut self.properties, (**properties).clone());
                Ok(Operation::SetProperties(Box::new(before)))
            }
            Operation::SetField { id, value } => {
                let known = self.fields.binary_search_by_key(id, |field| field.id);
                let at = known.map_err(|_| EditError::UnknownField(*id))?;
                let slot = &mut self.fields[at].value;
                Ok(Operation::SetField {
                    id: *id,
                    value: std::mem::replace(slot, value.clone()),
                })
            }
            Operation::SetRedacting { active, white } => Ok(Operation::SetRedacting {
                active: std::mem::replace(&mut self.redacts, *active),
                white: std::mem::replace(&mut self.whiteout, *white),
            }),
            Operation::SetLine { page, line, edit } => {
                let target = self.page_mut(*page)?;
                if *line >= target.text.len() {
                    return Err(EditError::UnknownPart(Part::Line(*line)));
                }
                let before = target.set_line(*line, edit.as_deref().cloned());
                Ok(Operation::SetLine {
                    page: *page,
                    line: *line,
                    edit: before.map(Box::new),
                })
            }
            Operation::SetLinks { page, links } => {
                let old = std::mem::replace(&mut self.page_mut(*page)?.links, links.clone());
                Ok(Operation::SetLinks {
                    page: *page,
                    links: old,
                })
            }
            Operation::SetImage { page, image, edit } => {
                let target = self.page_mut(*page)?;
                if *image >= target.images.len() {
                    return Err(EditError::UnknownPart(Part::Image(*image)));
                }
                let before = target.set_image(*image, edit.as_deref().cloned());
                Ok(Operation::SetImage {
                    page: *page,
                    image: *image,
                    edit: before.map(Box::new),
                })
            }
            Operation::TurnPage { page, quarters } => {
                self.page_mut(*page)?.turn(*quarters);
                Ok(Operation::TurnPage {
                    page: *page,
                    quarters: (4 - quarters % 4) % 4,
                })
            }
        }
    }
}

impl Document {
    fn page_mut(&mut self, page: usize) -> Result<&mut Page, EditError> {
        self.pages.get_mut(page).ok_or(EditError::UnknownPage(page))
    }

    pub fn page(&self, page: usize) -> Result<&Page, EditError> {
        self.pages.get(page).ok_or(EditError::UnknownPage(page))
    }
}

impl Page {
    pub(crate) fn position(&self, id: AnnotationId) -> Result<usize, EditError> {
        self.annotations
            .iter()
            .position(|annotation| annotation.id == id)
            .ok_or(EditError::UnknownAnnotation(id))
    }
}
