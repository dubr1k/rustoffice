use ro_codecs::CodecError;
use ro_i18n::{Language, Localize, localized_error};
use ro_opc::OpcError;
use ro_xlsx::XlsxError;

#[derive(Debug)]
pub enum XlsbError {
    /// Архив или запись повреждены.
    Package(OpcError),
    /// Книга после перевода не открылась.
    Workbook(XlsxError),
    NotXlsb,
    /// Записанный файл читается не так, как исходная книга.
    Unverified,
}

impl Localize for XlsbError {
    fn localize(&self, language: Language) -> String {
        let text = match self {
            Self::Package(error) => return error.localize(language),
            Self::Workbook(error) => return error.localize(language),
            Self::NotXlsb => {
                language.pick("это не двоичная книга XLSB", "this is not an XLSB workbook")
            }
            Self::Unverified => language.pick(
                "проверка XLSB не прошла, файл не записан",
                "the XLSB check failed, the file was not written",
            ),
        };
        text.to_owned()
    }
}

localized_error!(XlsbError);

impl From<OpcError> for XlsbError {
    fn from(error: OpcError) -> Self {
        Self::Package(error)
    }
}

impl From<CodecError> for XlsbError {
    fn from(error: CodecError) -> Self {
        Self::Package(error.into())
    }
}

impl From<XlsxError> for XlsbError {
    fn from(error: XlsxError) -> Self {
        Self::Workbook(error)
    }
}
