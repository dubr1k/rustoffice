use ro_i18n::{Language, Localize, Phrase, localized_error};
use ro_sheets::EditError;
use ro_xlsx::XlsxError;

#[derive(Debug)]
pub enum ChartBookError {
    /// Вид диаграммы противоречив или её запись не меняется.
    Chart(Phrase),
    /// Вложенная книга не принимает данные.
    Data(EditError),
    Book(XlsxError),
    /// Ряды взяты из разных мест книги.
    Scattered,
    /// Рядом с данными во вложенной книге стоят другие ячейки.
    Occupied,
    TooLarge,
    Broken,
    Mismatch,
}

impl From<EditError> for ChartBookError {
    fn from(error: EditError) -> Self {
        Self::Data(error)
    }
}

impl From<XlsxError> for ChartBookError {
    fn from(error: XlsxError) -> Self {
        Self::Book(error)
    }
}

impl Localize for ChartBookError {
    fn localize(&self, language: Language) -> String {
        let phrase = match self {
            Self::Chart(reason) => *reason,
            Self::Data(error) => return error.localize(language),
            Self::Book(error) => return error.localize(language),
            Self::Scattered => Phrase::new(
                "ряды диаграммы взяты из разных мест вложенной книги, её данные здесь не меняются",
                "the chart series come from different places of the embedded workbook, its data cannot be changed here",
            ),
            Self::Occupied => Phrase::new(
                "рядом с данными диаграммы во вложенной книге есть другие ячейки",
                "the embedded workbook has other cells next to the chart data",
            ),
            Self::TooLarge => Phrase::new(
                "в таблице диаграммы не больше 1000 строк и 256 столбцов, числа конечные",
                "a chart table has at most 1000 rows and 256 columns of finite numbers",
            ),
            Self::Mismatch => Phrase::new(
                "подписи или значения диаграммы расходятся с вложенной книгой. Сверьте данные перед правкой",
                "the chart labels or values differ from the embedded workbook. Check the data before editing",
            ),
            Self::Broken => Phrase::new(
                "запись диаграммы не читается",
                "the chart record cannot be read",
            ),
        };
        phrase.get(language).to_owned()
    }
}

localized_error!(ChartBookError);
