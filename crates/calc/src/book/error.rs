use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

use crate::address::CellKey;
use crate::syntax::ParseError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookError {
    WebResponse,
    UnknownSheet,
    DuplicateSheet(String),
    InvalidSheetName(String),
    InvalidName(String),
    Formula(ParseError),
    /// Число аргументов не подходит функции.
    Arguments(String),
    /// Ячейка принадлежит формуле массива, менять можно только массив целиком.
    ArrayMember(CellKey),
    /// Правка строк или столбцов разрезала бы таблицу.
    SplitsTable(String),
    /// Таблицу нельзя создать или изменить так.
    Table(Phrase),
    /// В ячейке формула, которую движок не разобрал: её ссылки не обновить.
    UnreadableFormula(CellKey),
    OutOfSheet,
    /// В книге нет связи с этим файлом.
    UnknownBook(String),
}

impl Localize for BookError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::WebResponse => tr!(
                language,
                "для ВЕБСЛУЖБА нужен адрес HTTP(S) до 2048 знаков и ответ до 32767 знаков",
                "WEBSERVICE needs an HTTP(S) URL of up to 2048 characters and a response of up to 32767 characters"
            ),
            Self::UnknownSheet => tr!(language, "нет такого листа", "no such sheet"),
            Self::DuplicateSheet(name) => tr!(
                language,
                "лист «{name}» уже есть",
                "sheet \"{name}\" already exists"
            ),
            Self::InvalidSheetName(name) => tr!(
                language,
                "недопустимое имя листа «{name}»",
                "invalid sheet name \"{name}\""
            ),
            Self::InvalidName(name) => tr!(
                language,
                "недопустимое имя «{name}»",
                "invalid name \"{name}\""
            ),
            Self::Formula(error) => {
                let error = error.localize(language);
                tr!(
                    language,
                    "ошибка в формуле: {error}",
                    "formula error: {error}"
                )
            }
            Self::Arguments(name) => {
                let name = crate::syntax::FormulaLocale::function(language, name);
                tr!(
                    language,
                    "неверное число аргументов функции {name}",
                    "wrong number of arguments for {name}"
                )
            }
            Self::ArrayMember(key) => {
                let cell = key.cell;
                tr!(
                    language,
                    "ячейка {cell} входит в формулу массива, изменить можно только весь массив",
                    "cell {cell} belongs to an array formula; only the whole array can be changed"
                )
            }
            Self::SplitsTable(name) => tr!(
                language,
                "таблица «{name}» потеряла бы заголовок, итоги или столбец",
                "table \"{name}\" would lose its header, totals or a column"
            ),
            Self::Table(reason) => reason.get(language).to_owned(),
            Self::UnreadableFormula(key) => {
                let cell = key.cell;
                tr!(
                    language,
                    "формула в ячейке {cell} не распознана, её ссылки нельзя обновить",
                    "the formula in cell {cell} was not understood, so its references cannot be updated"
                )
            }
            Self::UnknownBook(name) => tr!(
                language,
                "книга «{name}» не связана с этой. Сначала вставьте из неё ячейки со связью",
                "the workbook \"{name}\" is not linked to this one. Insert linked cells from it first"
            ),
            Self::OutOfSheet => tr!(
                language,
                "данные не помещаются на лист",
                "the data does not fit on the sheet"
            ),
        }
    }
}

localized_error!(BookError);

impl From<ParseError> for BookError {
    fn from(error: ParseError) -> Self {
        Self::Formula(error)
    }
}
