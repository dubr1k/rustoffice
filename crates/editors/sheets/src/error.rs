use ro_calc::{BookError, Range};
use ro_comments::CommentError;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    Book(BookError),
    UnknownStyle(u32),
    /// Ширина или высота вне пределов Excel.
    InvalidSize,
    /// Операция над всем листом потребовала бы слишком много записей.
    TooManyCells(Range),
    /// Перестановка строк исказила бы данные в этом месте.
    Unsortable {
        place: String,
        reason: Phrase,
    },
    /// Вокруг ячейки нет двух строк данных.
    NothingToSort,
    /// Столбец ключа вне сортируемого диапазона.
    SortColumn(u32),
    /// Объединять нечего: выделена одна ячейка.
    NothingToMerge,
    /// В выделении нет объединённых ячеек.
    NotMerged,
    /// Объединение удалило бы данные этой ячейки.
    MergeLoses(String),
    /// Вставка разрезала бы эту объединённую область.
    CutsMerged(Range),
    /// Вставляемому не хватает строк или столбцов листа.
    PastEdge,
    /// В книге не осталось бы ни одного видимого листа.
    LastSheet,
    /// Среди названных строк или столбцов скрытых нет.
    NothingHidden,
    /// На листе не осталось бы ни одного видимого столбца или строки.
    AllHidden,
    /// За один раз скрывают не больше стольких строк.
    TooManyLines(u32),
    /// Закрепить можно не больше стольких строк и столбцов.
    FrozenTooFar(u32),
    /// Строки, столбцы или имя листа менять нельзя. Причину назвал адаптер файла.
    Locked(Phrase),
    /// Защита листа не разрешает это действие.
    Protected(Phrase),
    /// Лист или структура книги уже защищены.
    AlreadyProtected,
    WrongPassword,
    /// Хеш пароля записан незнакомым способом.
    UncheckedPassword,
    /// Условное форматирование или проверка данных заданы неверно.
    Rule(Phrase),
    /// Значение не подходит проверке данных ячейки. Текст сообщения готов.
    Refused(String),
    /// Примечание пусто или его нет.
    Comment(CommentError),
    /// Ряд продолжить нельзя.
    Series(Phrase),
    /// Объяснение от языка M или DAX.
    Analysis {
        russian: String,
        english: String,
    },
}

impl From<CommentError> for EditError {
    fn from(error: CommentError) -> Self {
        Self::Comment(error)
    }
}

impl From<BookError> for EditError {
    fn from(error: BookError) -> Self {
        Self::Book(error)
    }
}

impl Localize for EditError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Book(error) => error.localize(language),
            Self::Comment(error) => error.localize(language),
            Self::Analysis { russian, english } => language.pick(russian, english).clone(),
            Self::UnknownStyle(id) => {
                tr!(
                    language,
                    "в книге нет стиля {id}",
                    "the workbook has no style {id}"
                )
            }
            Self::Rule(reason) | Self::Series(reason) => reason.get(language).to_owned(),
            Self::Refused(message) => message.clone(),
            Self::CutsMerged(range) => tr!(
                language,
                "вставка разрезает объединённые ячейки {range}, разделите их или выберите другое место",
                "the paste would cut through the merged cells {range}, split them or choose another place"
            ),
            Self::PastEdge => tr!(
                language,
                "вставка не помещается: здесь кончаются строки или столбцы листа",
                "the paste does not fit: the sheet runs out of rows or columns here"
            ),
            Self::InvalidSize => tr!(
                language,
                "недопустимая ширина столбца или высота строки",
                "invalid column width or row height"
            ),
            Self::Locked(reason) => {
                let reason = reason.get(language);
                tr!(
                    language,
                    "изменить нельзя, мешает {reason}",
                    "this cannot be changed because of {reason}"
                )
            }
            Self::Protected(what) => {
                let what = what.get(language);
                tr!(
                    language,
                    "лист защищён, не разрешено: {what}. Сначала снимите защиту листа",
                    "the sheet is protected, not allowed: {what}. Unprotect the sheet first"
                )
            }
            Self::AlreadyProtected => tr!(
                language,
                "защита уже стоит, сначала снимите её",
                "this is already protected, remove the protection first"
            ),
            Self::WrongPassword => tr!(
                language,
                "пароль не подходит",
                "the password does not match"
            ),
            Self::UncheckedPassword => tr!(
                language,
                "пароль записан способом, который RustOffice не проверяет",
                "the password is stored in a way RustOffice cannot check"
            ),
            Self::Unsortable { place, reason } => {
                let reason = reason.get(language);
                tr!(
                    language,
                    "отсортировать нельзя, помеха в {place}: {reason}",
                    "cannot sort because of {place}: {reason}"
                )
            }
            Self::NothingToMerge => tr!(
                language,
                "выделите хотя бы две ячейки",
                "select at least two cells"
            ),
            Self::NotMerged => tr!(
                language,
                "здесь нет объединённых ячеек",
                "there are no merged cells here"
            ),
            Self::MergeLoses(place) => tr!(
                language,
                "объединение удалит данные ячейки {place}: останется только первая. Перенесите их или объедините с удалением",
                "merging would delete the data in {place}: only the first cell is kept. Move the data or merge with discarding"
            ),
            Self::LastSheet => tr!(
                language,
                "в книге должен остаться хотя бы один видимый лист",
                "the workbook must keep at least one visible sheet"
            ),
            Self::NothingHidden => tr!(
                language,
                "здесь нет скрытых строк или столбцов",
                "there are no hidden rows or columns here"
            ),
            Self::AllHidden => tr!(
                language,
                "на листе должны остаться видимые строки и столбцы",
                "the sheet must keep visible rows and columns"
            ),
            Self::TooManyLines(limit) => tr!(
                language,
                "за один раз можно скрыть не больше {limit} строк",
                "at most {limit} rows can be hidden at once"
            ),
            Self::FrozenTooFar(limit) => tr!(
                language,
                "закрепить можно не больше {limit} строк и столбцов",
                "at most {limit} rows and columns can be frozen"
            ),
            Self::NothingToSort => tr!(
                language,
                "сортировать нечего, вокруг ячейки меньше двух строк данных",
                "nothing to sort, there are fewer than two rows of data around the cell"
            ),
            Self::SortColumn(column) => {
                let column = ro_calc::column_name(*column);
                tr!(
                    language,
                    "столбец {column} не входит в сортируемый диапазон",
                    "column {column} is outside the sorted range"
                )
            }
            Self::TooManyCells(range) => tr!(
                language,
                "диапазон {range} слишком велик для этой операции",
                "range {range} is too large for this operation"
            ),
        }
    }
}

localized_error!(EditError);
