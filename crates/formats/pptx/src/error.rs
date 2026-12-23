use ro_codecs::CodecError;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};
use ro_opc::OpcError;

#[derive(Debug)]
pub enum PptxError {
    Package(OpcError),
    /// Главная часть пакета не является презентацией.
    NotPresentation(String),
    /// Правку нельзя записать, не потеряв данные.
    Unsupported(Phrase),
    /// У новой фигуры нет изображения или содержимого, которое нужно записать.
    MissingMedia,
    /// Записанный файл прочитался иначе, чем ожидалось. Копия не создаётся.
    Verification {
        slide: usize,
    },
    /// То же для состава секций.
    Sections,
    /// То же для произвольных показов и настройки показа.
    Shows,
    /// То же для образцов и макетов.
    Pages,
    /// То же для свойств документа.
    Properties,
    /// Код макросов читается не так, как записан.
    Macros,
}

impl From<OpcError> for PptxError {
    fn from(error: OpcError) -> Self {
        Self::Package(error)
    }
}

impl From<CodecError> for PptxError {
    fn from(error: CodecError) -> Self {
        Self::Package(error.into())
    }
}

impl Localize for PptxError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Package(error) => error.localize(language),
            Self::NotPresentation(kind) => tr!(
                language,
                "это не презентация PowerPoint: {kind}",
                "this is not a PowerPoint presentation: {kind}"
            ),
            Self::Unsupported(what) => {
                let what = what.get(language);
                tr!(
                    language,
                    "запись пока не поддерживает: {what}",
                    "saving does not support this yet: {what}"
                )
            }
            Self::MissingMedia => tr!(
                language,
                "у новой фигуры нет содержимого для записи",
                "a new shape has no content to write"
            ),
            Self::Sections => tr!(
                language,
                "проверка записи не прошла: секции прочитались иначе",
                "write verification failed: sections were read back differently"
            ),
            Self::Shows => tr!(
                language,
                "проверка записи не прошла: произвольные показы прочитались иначе",
                "write verification failed: custom shows were read back differently"
            ),
            Self::Macros => tr!(
                language,
                "не совпал код макросов",
                "macro code did not round-trip"
            ),
            Self::Properties => tr!(
                language,
                "проверка записи не прошла: свойства документа прочитались иначе",
                "write verification failed: the document properties were read back differently"
            ),
            Self::Pages => tr!(
                language,
                "проверка записи не прошла: образцы или макеты прочитались иначе",
                "write verification failed: masters or layouts were read back differently"
            ),
            Self::Verification { slide } => tr!(
                language,
                "проверка записи не прошла: слайд {slide} прочитался иначе",
                "write verification failed: slide {slide} was read back differently"
            ),
        }
    }
}

localized_error!(PptxError);
