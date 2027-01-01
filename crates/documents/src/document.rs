use std::sync::Arc;

use ro_calc::{Environment, TextPlatform};
use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_encryption::Password;
use ro_i18n::Phrase;
use ro_markdown_format::MarkdownFile;
use ro_opc::PackageTraits;
use ro_pdf_format::PdfFile;
use ro_pptx::PptxFile;
use ro_session::{DocumentId, Model, Revision, Session};
use ro_source::{Source, Syntax};
use ro_xlsx::XlsxFile;

use crate::{DocumentError, DocumentKind, Foreign, Origin, foreign, locked};

/// Условия открытия задают пределы разбора и окружение для расчёта формул.
#[derive(Debug, Clone)]
pub struct OpenOptions {
    pub limits: Limits,
    pub environment: Environment,
    /// Как читать таблицу в тексте.
    pub table: ro_delimited::Options,
    /// Пароли, которые назвал пользователь. Проверяются по порядку.
    pub passwords: Vec<Password>,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            table: ro_delimited::Options::default(),
            passwords: Vec::new(),
            environment: Environment {
                platform: if cfg!(target_os = "macos") {
                    TextPlatform::Mac
                } else {
                    TextPlatform::Windows
                },
                ..Environment::default()
            },
        }
    }
}

/// Исходный файл и сеанс правки.
///
/// Исходник не меняется и общий для всех копий документа.
pub struct Opened<F, M: Model> {
    pub file: Arc<F>,
    pub session: Session<M>,
    /// Файл другого формата, из которого прочитан документ.
    pub origin: Option<Arc<Origin>>,
    /// Пароль на открытие файла.
    pub password: Option<Password>,
    /// Почему человек за этим окном документ только читает.
    pub viewing: Option<Phrase>,
}

impl<F, M: Model> Clone for Opened<F, M> {
    fn clone(&self) -> Self {
        Self {
            file: Arc::clone(&self.file),
            session: self.session.clone(),
            origin: self.origin.clone(),
            password: self.password.clone(),
            viewing: self.viewing,
        }
    }
}

impl<F, M: Model> Opened<F, M> {
    pub(crate) fn boxed((file, model): (F, M)) -> Box<Self> {
        Box::new(Self {
            file: Arc::new(file),
            session: Session::new(model),
            origin: None,
            password: None,
            viewing: None,
        })
    }

    pub(crate) fn with_origin(mut self: Box<Self>, origin: Origin) -> Box<Self> {
        self.origin = Some(Arc::new(origin));
        self
    }
}

/// Копия — независимый снимок для записи в фоне.
#[derive(Clone)]
pub enum OpenDocument {
    Writer(Box<Opened<DocxFile, ro_writer::Document>>),
    Sheets(Box<Opened<XlsxFile, ro_sheets::Workbook>>),
    Slides(Box<Opened<PptxFile, ro_slides::Presentation>>),
    Markdown(Box<Opened<MarkdownFile, Source>>),
    Latex(Box<Opened<MarkdownFile, Source>>),
    Pdf(Box<Opened<PdfFile, ro_pdf::Document>>),
}

/// Свойства файла, о которых предупреждают до правки.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Traits {
    pub has_macros: bool,
    pub is_signed: bool,
    pub has_active_content: bool,
    pub lost_protection: bool,
    /// Адреса внешних источников. Программа к ним не обращается.
    pub external_targets: Vec<String>,
}

impl From<&PackageTraits> for Traits {
    fn from(traits: &PackageTraits) -> Self {
        Self {
            has_macros: traits.has_macros,
            is_signed: traits.has_signature,
            has_active_content: traits.has_active_content,
            lost_protection: false,
            external_targets: traits.external_targets.clone(),
        }
    }
}

/// Выполняет выражение для документа любого вида.
macro_rules! each {
    ($document:expr, $opened:ident => $body:expr) => {
        match $document {
            OpenDocument::Writer($opened) => $body,
            OpenDocument::Sheets($opened) => $body,
            OpenDocument::Slides($opened) => $body,
            OpenDocument::Markdown($opened) | OpenDocument::Latex($opened) => $body,
            OpenDocument::Pdf($opened) => $body,
        }
    };
}

impl OpenDocument {
    pub fn open(bytes: impl Into<Arc<[u8]>>, options: &OpenOptions) -> Result<Self, DocumentError> {
        Self::open_with_syntax(bytes.into(), options, Syntax::Markdown)
    }

    fn open_with_syntax(
        bytes: Arc<[u8]>,
        options: &OpenOptions,
        syntax: Syntax,
    ) -> Result<Self, DocumentError> {
        let limits = options.limits;
        if ro_compound::is_compound(&bytes) {
            return locked::package(&bytes, options);
        }
        let (kind, foreign) = DocumentKind::detect(&bytes, limits)?;
        if let Some(format) = foreign {
            return foreign::read(format, &bytes, options);
        }
        let mut document = match kind {
            DocumentKind::Writer => Self::Writer(Opened::boxed(DocxFile::open(bytes, limits)?)),
            DocumentKind::Sheets => {
                let environment = options.environment.clone();
                Self::Sheets(Opened::boxed(XlsxFile::open(bytes, limits, environment)?))
            }
            DocumentKind::Slides => Self::Slides(Opened::boxed(PptxFile::open(bytes, limits)?)),
            DocumentKind::Markdown => {
                let (file, source) = MarkdownFile::open(&bytes, limits)?;
                Self::Markdown(Opened::boxed((file, source.with_syntax(syntax))))
            }
            DocumentKind::Latex => Self::latex(&bytes, limits)?,
            DocumentKind::Pdf => locked::pdf(&bytes, options)?,
        };
        document.select_start();
        Ok(document)
    }

    /// Открывает файл с этим расширением. Оно нужно форматам, которые по
    /// содержимому не отличить от текста.
    pub fn open_named(
        bytes: impl Into<Arc<[u8]>>,
        extension: &str,
        options: &OpenOptions,
    ) -> Result<Self, DocumentError> {
        let bytes = bytes.into();
        let Some(format) = Foreign::of(&bytes, extension) else {
            return Self::open_own(bytes, extension, options);
        };
        let mut document = foreign::read(format, &bytes, options)?;
        document.select_start();
        Ok(document)
    }

    /// Открывает файл, который записала сама программа. Часть проекта LaTeX по
    /// содержимому не отличить от заметки, поэтому нужно расширение.
    pub fn open_own(
        bytes: impl Into<Arc<[u8]>>,
        extension: &str,
        options: &OpenOptions,
    ) -> Result<Self, DocumentError> {
        let bytes = bytes.into();
        let syntax =
            ro_source::CodeLanguage::detect(extension).map_or(Syntax::Markdown, Syntax::Code);
        let document = Self::open_with_syntax(Arc::clone(&bytes), options, syntax)?;
        let mut extensions = DocumentKind::Latex.extensions().iter();
        let is_latex = extensions.any(|own| own.eq_ignore_ascii_case(extension));
        match document {
            Self::Markdown(_) if is_latex => Self::latex(&bytes, options.limits),
            document => Ok(document),
        }
    }

    fn latex(bytes: &[u8], limits: Limits) -> Result<Self, DocumentError> {
        let (file, source) = MarkdownFile::open(bytes, limits)?;
        let source = source.with_syntax(Syntax::Latex);
        Ok(Self::Latex(Opened::boxed((file, source))))
    }

    /// Файл другого формата, из которого прочитан документ. У такого
    /// документа ещё нет своего файла Office.
    pub fn origin(&self) -> Option<&Origin> {
        each!(self, opened => opened.origin.as_deref())
    }

    pub(crate) fn set_origin(&mut self, origin: Origin) {
        each!(self, opened => opened.origin = Some(Arc::new(origin)));
    }

    pub(crate) fn remember_source_traits(&mut self, traits: Traits) {
        each!(self, opened => {
            if let Some(origin) = &mut opened.origin {
                Arc::make_mut(origin).original = traits;
            }
        });
    }

    /// При проверке потерь учитываем и входной файл. Промежуточный
    /// документ редактора уже может не содержать макросов и подписи.
    pub fn source_traits(&self) -> Traits {
        let mut traits = self.traits();
        if let Some(origin) = self.origin() {
            traits.has_macros |= origin.original.has_macros;
            traits.is_signed |= origin.original.is_signed;
            traits.lost_protection |= origin.original.lost_protection;
            traits.has_active_content |= origin.original.has_active_content;
        }
        traits
    }

    /// Запоминает исходный файл: правки запишутся в его копию.
    pub(crate) fn set_source(&mut self, source: Arc<[u8]>) {
        each!(self, opened => {
            if let Some(origin) = opened.origin.as_mut().and_then(Arc::get_mut) {
                origin.source = Some(source);
            }
        });
    }

    /// Ставит выделение в начало: первый абзац, видимый лист или слайд.
    pub(crate) fn select_start(&mut self) {
        match self {
            Self::Writer(opened) => {
                if let Some(first) = opened.session.model().paragraphs().first() {
                    let start = ro_writer::Position::new(first.id, 0);
                    opened.session.select(ro_writer::Selection::caret(start));
                }
            }
            Self::Sheets(opened) => {
                if let Some(sheet) = opened.session.model().first_sheet() {
                    let key = ro_calc::CellKey::new(sheet, Default::default());
                    opened.session.select(ro_sheets::Selection::cell(key));
                }
            }
            Self::Slides(opened) => {
                if let Some(slide) = opened.session.model().slides.first() {
                    let selection = ro_slides::Selection::slide(slide.id);
                    opened.session.select(selection);
                }
            }
            Self::Markdown(_) | Self::Latex(_) | Self::Pdf(_) => {}
        }
    }

    /// Новый документ. PDF с нуля не создаётся.
    pub fn blank(kind: DocumentKind, options: &OpenOptions) -> Result<Self, DocumentError> {
        let environment = options.environment.clone();
        let language = environment.language;
        let mut document = match kind {
            DocumentKind::Writer => Self::Writer(Opened::boxed(DocxFile::blank(language)?)),
            DocumentKind::Sheets => Self::Sheets(Opened::boxed(XlsxFile::blank(environment)?)),
            DocumentKind::Slides => Self::Slides(Opened::boxed(PptxFile::blank(language)?)),
            DocumentKind::Markdown => Self::Markdown(Opened::boxed(Default::default())),
            DocumentKind::Latex => {
                let text = ro_latex::blank(language);
                // Курсор встаёт туда, где начинается текст.
                let start = text.find("\n\n\\end{document}").unwrap_or(0);
                let source = Source::new(text).with_syntax(Syntax::Latex);
                let mut opened = Opened::boxed((MarkdownFile::default(), source));
                opened.session.select(ro_source::Selection::caret(start));
                Self::Latex(opened)
            }
            DocumentKind::Pdf => {
                return Err(DocumentError::Unsupported(Phrase::new(
                    "создание PDF с нуля",
                    "creating a PDF from scratch",
                )));
            }
        };
        document.select_start();
        Ok(document)
    }

    pub fn kind(&self) -> DocumentKind {
        match self {
            Self::Writer(_) => DocumentKind::Writer,
            Self::Sheets(_) => DocumentKind::Sheets,
            Self::Slides(_) => DocumentKind::Slides,
            Self::Markdown(_) => DocumentKind::Markdown,
            Self::Latex(_) => DocumentKind::Latex,
            Self::Pdf(_) => DocumentKind::Pdf,
        }
    }

    /// Собирает файл с текущими правками. Адаптер перечитывает результат и
    /// сверяет его с документом, прежде чем вернуть.
    pub fn write(&self) -> Result<Vec<u8>, DocumentError> {
        Ok(each!(self, opened => opened.file.write(opened.session.model())?))
    }

    pub fn traits(&self) -> Traits {
        match self {
            Self::Writer(opened) => opened.file.traits().into(),
            Self::Sheets(opened) => opened.file.traits().into(),
            Self::Slides(opened) => opened.file.traits().into(),
            Self::Markdown(_) | Self::Latex(_) => Traits::default(),
            Self::Pdf(opened) => Traits {
                is_signed: opened.session.model().is_signed,
                ..Traits::default()
            },
        }
    }

    /// Проект VBA документа. Код отсюда не запускается.
    pub fn macros(&self) -> Option<&Arc<ro_macros::Project>> {
        match self {
            Self::Writer(opened) => opened.session.model().macros.as_ref(),
            Self::Sheets(opened) => opened.session.model().macros.as_ref(),
            Self::Slides(opened) => opened.session.model().macros.as_ref(),
            Self::Markdown(_) | Self::Latex(_) | Self::Pdf(_) => None,
        }
    }

    /// Подписи открытого файла. У файлов Office проверяется только то, что
    /// подпись есть.
    pub fn signatures(&self) -> &[ro_pdf::Signature] {
        match self {
            Self::Pdf(opened) => opened.file.signatures(),
            _ => &[],
        }
    }

    /// Что сохраняется, но не показывается.
    pub fn notices(&self) -> Vec<Phrase> {
        let mut notices = match self {
            Self::Writer(opened) => opened.file.notices().to_vec(),
            Self::Sheets(opened) => opened.file.notices().to_vec(),
            Self::Slides(_) | Self::Markdown(_) | Self::Latex(_) => Vec::new(),
            Self::Pdf(opened) => opened.file.notices().to_vec(),
        };
        if let Some(origin) = self.origin() {
            notices.extend(&origin.notices);
        }
        notices
    }

    /// Причина, по которой документ нельзя менять.
    pub fn read_only(&self) -> Option<Phrase> {
        let viewing = each!(self, opened => opened.viewing);
        viewing.or(match self {
            Self::Pdf(opened) => opened.session.model().read_only,
            _ => None,
        })
    }

    /// Запрещает или снова разрешает правки. Сам файл это не меняет.
    pub fn set_viewing(&mut self, reason: Option<Phrase>) {
        each!(self, opened => opened.viewing = reason);
    }

    pub fn id(&self) -> DocumentId {
        each!(self, opened => opened.session.id())
    }

    pub fn revision(&self) -> Revision {
        each!(self, opened => opened.session.revision())
    }

    pub fn is_dirty(&self) -> bool {
        each!(self, opened => opened.session.is_dirty())
    }

    /// Отмечает ревизию сохранённой. Правки, сделанные во время записи,
    /// остаются несохранёнными.
    pub fn mark_saved(&mut self, revision: Revision) -> bool {
        each!(self, opened => opened.session.mark_saved(revision))
    }

    /// Все правки участника получил ведущий.
    pub fn mark_delivered(&mut self) {
        each!(self, opened => opened.session.mark_delivered());
    }

    /// Содержимое отличается от файла, к которому относится документ.
    pub fn mark_unsaved(&mut self) {
        each!(self, opened => opened.session.mark_unsaved());
    }

    pub fn undo(&mut self) -> bool {
        each!(self, opened => opened.session.undo())
    }

    pub fn redo(&mut self) -> bool {
        each!(self, opened => opened.session.redo())
    }

    pub fn undo_label(&self) -> Option<Phrase> {
        each!(self, opened => opened.session.undo_label())
    }

    pub fn redo_label(&self) -> Option<Phrase> {
        each!(self, opened => opened.session.redo_label())
    }
}
