//! Виды открытых вкладок. Вид хранит прокрутку и вёрстку, документ о нём не
//! знает.

use std::path::Path;
use std::sync::Arc;

use egui::{Response, Ui};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_latex_view::{LatexView, PagePlace, Paper};
use ro_markdown_view::{MarkdownView, PictureFolder, ReadPicture};
use ro_pdf_view::{PdfSource, PdfView};
use ro_sheets_view::SheetsView;
use ro_shell::Tab;
use ro_slides_view::SlidesView;
use ro_view_kit::Kit;
use ro_writer_view::WriterView;

/// Файл рисунка больше этого предпросмотр не читает.
const MAX_PICTURE: u64 = 64 << 20;

pub fn read_local_picture(document: &Path, address: &str) -> Option<Vec<u8>> {
    ro_storage::read_beside(document, address, MAX_PICTURE).ok()
}

/// Ответ на ссылку, которая запускает программу или сценарий.
pub fn blocked(language: Language) -> &'static str {
    language.pick(
        "ссылка запускает действие, которое RustOffice не выполняет",
        "the link starts an action that RustOffice does not run",
    )
}

pub enum View {
    Writer(Box<WriterView>),
    Sheets(Box<SheetsView>),
    Slides(Box<SlidesView>),
    Markdown(Box<MarkdownView>),
    /// Исходник и собранный из него документ.
    Latex(Box<LatexView>, Option<OpenDocument>),
    Pdf(Box<PdfView>, PdfSource),
}

pub struct Shown {
    /// Область документа: фокус и контекстное меню.
    pub response: Response,
    pub error: Option<String>,
    /// Адрес, который пользователь попросил открыть.
    pub link: Option<String>,
    /// Имя в исходнике LaTeX, от которого просили перейти.
    pub name: Option<usize>,
    /// Место в исходнике, из которого взят абзац на странице.
    pub page: Option<PagePlace>,
}

impl View {
    pub fn cancel_composition(&mut self) {
        match self {
            Self::Writer(view) => view.cancel_composition(),
            Self::Slides(view) => view.cancel_composition(),
            Self::Markdown(view) => view.cancel_composition(),
            Self::Latex(view, _) => view.cancel_composition(),
            Self::Sheets(view) => view.cancel_composition(),
            // Составной ввод в полях PDF ведёт egui.
            Self::Pdf(..) => {}
        }
    }

    pub fn new(document: &OpenDocument) -> Self {
        match document {
            OpenDocument::Writer(_) => Self::Writer(Box::default()),
            OpenDocument::Sheets(_) => Self::Sheets(Box::default()),
            OpenDocument::Slides(_) => Self::Slides(Box::default()),
            OpenDocument::Markdown(_) => Self::Markdown(Box::default()),
            OpenDocument::Latex(_) => Self::Latex(Box::default(), None),
            OpenDocument::Pdf(opened) => {
                let file = Arc::clone(&opened.file);
                let source = PdfSource {
                    bytes: Arc::clone(file.bytes()),
                    marked: Arc::new(move |document, import| {
                        file.marked(document, import).ok().flatten()
                    }),
                };
                Self::Pdf(Box::default(), source)
            }
        }
    }

    /// Рисует документ и применяет к нему ввод.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        tab: &mut Tab,
        author: &str,
    ) -> Option<Shown> {
        let (zoom, editable) = (tab.zoom(), tab.document.read_only().is_none());
        let shown = match (self, &mut tab.document) {
            (Self::Writer(view), OpenDocument::Writer(opened)) => {
                let file = Arc::clone(&opened.file);
                let resource = |name: &str| file.resource(name);
                let session = &mut opened.session;
                let editable = editable && !session.model().is_frozen();
                let shown = view.show(ui, kit, session, zoom, editable, &resource);
                Shown {
                    response: shown.response,
                    error: shown.error,
                    link: shown.link,
                    name: None,
                    page: None,
                }
            }
            (Self::Sheets(view), OpenDocument::Sheets(opened)) => {
                let file = Arc::clone(&opened.file);
                let resource = |name: &str| file.resource(name);
                let session = &mut opened.session;
                let shown = view.show(ui, kit, session, zoom, editable, &resource);
                Shown {
                    response: shown.response,
                    error: shown.error,
                    link: shown.link,
                    name: None,
                    page: None,
                }
            }
            (Self::Slides(view), OpenDocument::Slides(opened)) => {
                let file = Arc::clone(&opened.file);
                let resource = |name: &str| file.resource(name);
                let session = &mut opened.session;
                let shown = view.show(ui, kit, session, zoom, editable, &resource);
                Shown {
                    response: shown.response,
                    error: shown.error,
                    link: None,
                    name: None,
                    page: None,
                }
            }
            (Self::Markdown(view), OpenDocument::Markdown(opened)) => {
                let read: ReadPicture = Arc::new(read_local_picture);
                let folder = tab.source.as_ref().map(|source| PictureFolder {
                    document: &source.path,
                    read: &read,
                });
                let session = &mut opened.session;
                let shown = view.show(ui, kit, session, zoom, editable, folder);
                Shown {
                    response: shown.response,
                    error: shown.error,
                    link: shown.link,
                    name: None,
                    page: None,
                }
            }
            (Self::Latex(view, paper), OpenDocument::Latex(opened)) => {
                let waiting = crate::typesetting::WAITING.get(kit.language);
                let session = &mut opened.session;
                let look = (zoom, editable);
                let shown = match paper {
                    Some(OpenDocument::Writer(paper)) => {
                        let file = Arc::clone(&paper.file);
                        let paper = Paper {
                            session: &mut paper.session,
                            resource: &|name: &str| file.resource(name),
                        };
                        view.show(ui, kit, session, look, Some(paper), waiting)
                    }
                    _ => view.show(ui, kit, session, look, None, waiting),
                };
                Shown {
                    response: shown.response,
                    error: shown.error,
                    link: shown.link,
                    name: shown.asked,
                    page: shown.place,
                }
            }
            (Self::Pdf(view, source), OpenDocument::Pdf(opened)) => {
                let shown = view.show(ui, kit, &mut opened.session, zoom, source);
                let (mut error, mut link) = (None, None);
                if let Some((page, text)) = shown.blank_text {
                    error = ro_shell::actions::paste_pdf_text(
                        &mut tab.document,
                        Some(page),
                        &text,
                        kit.language,
                        author,
                    )
                    .err();
                }
                if let Some((page, id)) = shown.erased {
                    let action = ro_shell::Action::EraseInk(page, id);
                    error = ro_shell::actions::run(&mut tab.document, &action, kit.language).err();
                }
                if let Some(line) = shown.drawn {
                    let line = ro_shell::actions::PenLine {
                        page: line.page,
                        ink: line.ink,
                        color: line.color,
                        is_more: line.is_more,
                    };
                    let document = &mut tab.document;
                    let action = ro_shell::Action::Draw(line);
                    error =
                        ro_shell::actions::run_as(document, &action, kit.language, None, author)
                            .err();
                }
                if let Some(placed) = shown.placed {
                    let action = ro_shell::Action::PlaceMark {
                        rect: placed.rect,
                        is_step: placed.is_step,
                    };
                    let document = &mut tab.document;
                    error = ro_shell::actions::run(document, &action, kit.language).err();
                }
                if let Some(typed) = shown.typed {
                    let (page, line) = (typed.page, typed.line);
                    let action = ro_shell::actions::ContentAction::Text(page, line, typed.text);
                    let action = ro_shell::Action::Content(action);
                    let document = &mut tab.document;
                    error = ro_shell::actions::run(document, &action, kit.language).err();
                }
                for (id, value) in shown.filled {
                    let action = ro_shell::Action::FillField(id, value);
                    let document = &mut tab.document;
                    let result = ro_shell::actions::run(document, &action, kit.language);
                    error = error.or(result.err());
                }
                match shown.asked {
                    Some(ro_pdf::LinkTarget::Web(address)) => link = Some(address),
                    Some(ro_pdf::LinkTarget::Blocked) => {
                        error = Some(blocked(kit.language).to_owned());
                    }
                    Some(ro_pdf::LinkTarget::Place(_)) | None => {}
                }
                Shown {
                    response: shown.response,
                    error,
                    link,
                    name: None,
                    page: None,
                }
            }
            _ => return None,
        };
        Some(shown)
    }

    /// Набирают ли сейчас ячейку, имя листа или секции. В документ это ещё не
    /// вошло.
    pub fn is_entering(&self) -> bool {
        match self {
            Self::Sheets(view) => view.is_entering(),
            Self::Slides(view) => view.is_renaming(),
            _ => false,
        }
    }

    /// Открыт ли вместо слайда сортировщик.
    pub fn is_sorting(&self) -> bool {
        matches!(self, Self::Slides(view) if view.is_sorting())
    }

    /// Записывает начатую ячейку. При ошибке показывает её и возвращает причину.
    pub fn settle(
        &mut self,
        document: &mut OpenDocument,
        language: Language,
    ) -> Result<(), String> {
        match (self, document) {
            (Self::Sheets(view), OpenDocument::Sheets(opened)) => {
                view.settle(&mut opened.session, language)
            }
            _ => Ok(()),
        }
    }

    /// Осталась ли в ячейке формула, которую книга не приняла.
    pub fn is_broken(&self) -> bool {
        matches!(self, Self::Sheets(view) if view.is_broken())
    }

    /// Исправляли ли распознанные слова, которые ещё не добавили в документ.
    pub fn has_corrections(&self) -> bool {
        let review = self.pdf().and_then(|view| view.review.as_ref());
        review.is_some_and(|review| review.layer.words.iter().any(|word| word.corrected))
    }

    /// Окно показало поверх документа вопрос или список команд: клавиатура
    /// принадлежит им.
    pub fn stay_behind(&mut self, is_behind: bool) {
        if let Self::Sheets(view) = self {
            view.is_behind = is_behind;
        }
    }

    /// Двойной щелчок по ячейке сначала узнает код книги.
    pub fn hand_over_doubles(&mut self, is_on: bool) {
        if let Self::Sheets(view) = self {
            view.hands_over_doubles = is_on;
        }
    }

    pub fn take_doubled(&mut self) -> Option<ro_calc::CellKey> {
        match self {
            Self::Sheets(view) => view.doubled.take(),
            _ => None,
        }
    }

    /// Начинает правку выделенной ячейки, как двойной щелчок.
    pub fn enter(&mut self, document: &mut OpenDocument, language: Language) -> Result<(), String> {
        match (self, document) {
            (Self::Sheets(view), OpenDocument::Sheets(own)) => {
                view.enter(&mut own.session, language)
            }
            _ => Ok(()),
        }
    }

    pub fn pdf(&self) -> Option<&PdfView> {
        match self {
            Self::Pdf(view, _) => Some(view),
            _ => None,
        }
    }

    pub fn pdf_mut(&mut self) -> Option<&mut PdfView> {
        match self {
            Self::Pdf(view, _) => Some(view),
            _ => None,
        }
    }
}
