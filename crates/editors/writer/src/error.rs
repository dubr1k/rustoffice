use ro_comments::CommentError;
use ro_equations::EquationError;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

use crate::ParagraphId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    UnknownParagraph(ParagraphId),
    /// Диапазон выходит за текст или разрывает символ.
    InvalidRange {
        start: usize,
        end: usize,
    },
    /// Правка удалила бы объект, который пока нельзя восстановить из файла.
    ProtectedObject {
        what: String,
    },
    UnknownStyle(String),
    Equation(EquationError),
    Comment(CommentError),
    /// В указанном месте нет формулы.
    NoEquation,
    /// Формула содержит то, чего строчная запись не выражает.
    ProtectedEquation,
    /// Описать новый список в файле пока нельзя.
    NoList,
    /// Выше нет списка, который можно продолжить.
    NoPreviousList,
    /// Адрес не ведёт ни на веб-страницу, ни на почту, ни на закладку.
    InvalidLink,
    /// В выделении нет ссылки.
    NoLink,
    NoBookmark,
    /// В документе нет такого элемента управления.
    NoControl,
    /// В документе нет источника с таким именем.
    NoSource,
    /// Такое поле приложение не считает.
    UnknownField,
    /// Правка удалила бы только начало или только конец поля.
    SplitField,
    /// Текст сноски пуст или слишком длинный.
    InvalidNote,
    /// В выделении нет сноски.
    NoNote,
    /// В сноске есть то, что нельзя заменить простым текстом.
    ComplexNote,
    /// Нельзя соединить абзацы из разных ячеек или удалить последний абзац ячейки.
    Structure(Phrase),
    UnsupportedPicture,
    /// Правку запрещает ограничение документа.
    Protected(crate::ProtectionMode),
    WrongPassword,
    /// Хеш пароля записан незнакомым способом.
    UncheckedPassword,
    /// Содержимое фрагмента не согласовано: длины форматов или число объектов.
    InvalidFragment,
}

impl Localize for EditError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::UnknownParagraph(id) => tr!(language, "нет абзаца {id}", "no paragraph {id}"),
            Self::InvalidRange { start, end } => tr!(
                language,
                "диапазон {start}..{end} не совпадает с границами символов",
                "range {start}..{end} does not fall on character boundaries"
            ),
            Self::ProtectedObject { what } => tr!(
                language,
                "правка удалит объект «{what}», он пока доступен только для чтения",
                "this edit would remove the object \"{what}\", which is read-only for now"
            ),
            Self::UnknownStyle(id) => tr!(
                language,
                "в документе нет стиля {id}",
                "the document has no style {id}"
            ),
            Self::Equation(error) => error.localize(language),
            Self::Comment(error) => error.localize(language),
            Self::NoEquation => tr!(
                language,
                "в этом месте нет формулы",
                "there is no equation at this place"
            ),
            Self::ProtectedEquation => tr!(
                language,
                "в формуле есть элементы или оформление, которые RustOffice не умеет записывать, поэтому она доступна только для чтения",
                "the equation has elements or formatting that RustOffice cannot write, so it is read-only"
            ),
            Self::NoList => tr!(
                language,
                "здесь нет пункта нумерованного списка",
                "there is no numbered list item here"
            ),
            Self::NoPreviousList => tr!(
                language,
                "выше нет такого же списка, который можно продолжить",
                "there is no list of the same kind above to continue"
            ),
            Self::InvalidLink => tr!(
                language,
                "адрес должен начинаться с https://, http://, mailto: или # и не содержать пробелов",
                "the address must start with https://, http://, mailto: or # and contain no spaces"
            ),
            Self::InvalidNote => tr!(
                language,
                "введите текст сноски, не длиннее 64 КБ",
                "enter the note text, 64 KB at most"
            ),
            Self::NoNote => tr!(
                language,
                "в этом месте нет сноски",
                "there is no note at this place"
            ),
            Self::ComplexNote => tr!(
                language,
                "в сноске есть оформление или объекты, которые пропали бы при замене текста",
                "the note has formatting or objects that replacing the text would lose"
            ),
            Self::NoLink => tr!(
                language,
                "в этом месте нет ссылки",
                "there is no link at this place"
            ),
            Self::NoBookmark => tr!(
                language,
                "в документе нет такой закладки",
                "the document has no such bookmark"
            ),
            Self::NoControl => tr!(
                language,
                "в документе нет такого элемента управления",
                "the document has no such control"
            ),
            Self::NoSource => tr!(
                language,
                "в документе нет такого источника",
                "the document has no such source"
            ),
            Self::UnknownField => tr!(
                language,
                "такое поле не поддерживается",
                "this field is not supported"
            ),
            Self::SplitField => tr!(
                language,
                "здесь проходит граница оглавления или указателя, их можно удалить только целиком",
                "a table of contents or an index begins or ends here; it can only be deleted as a whole"
            ),
            Self::Structure(detail) => detail.localize(language),
            Self::Protected(mode) => {
                let mode = mode.label().get(language);
                tr!(
                    language,
                    "правка документа ограничена: {mode}",
                    "editing of this document is restricted: {mode}"
                )
            }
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
            Self::UnsupportedPicture => Phrase::new(
                "Нужен исправный рисунок PNG или JPEG",
                "Use an intact PNG or JPEG picture",
            )
            .get(language)
            .to_owned(),
            Self::InvalidFragment => tr!(
                language,
                "несогласованный фрагмент текста",
                "inconsistent text fragment"
            ),
        }
    }
}

localized_error!(EditError);

impl From<CommentError> for EditError {
    fn from(error: CommentError) -> Self {
        Self::Comment(error)
    }
}
