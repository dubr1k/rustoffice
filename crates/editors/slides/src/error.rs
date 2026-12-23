use ro_comments::CommentError;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

use crate::{ShapeId, SlideId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    UnknownSlide(SlideId),
    UnknownShape(ShapeId),
    UnknownParagraph(usize),
    InvalidRange {
        start: usize,
        end: usize,
    },
    /// У фигуры нет редактируемого текста.
    NoText(String),
    /// Текст поля или формулы вычисляет PowerPoint.
    Locked(String),
    /// Выбранный объект — не таблица.
    NoTable(String),
    /// Ячейки не составляют прямоугольник.
    NotMerged,
    /// Такое оформление этому объекту не задать.
    NoLook(String),
    /// Объект хранит данные, которые без его файла не записать.
    Foreign(String),
    /// Такого места в списке нет.
    UnknownPlace(usize),
    /// Секции с таким номером нет.
    UnknownSection(usize),
    /// Название состоит из одних пробелов.
    NoName,
    /// Произвольного показа с таким номером нет.
    UnknownShow(u32),
    /// Показ с таким названием уже есть.
    SameName,
    /// В произвольном показе нет слайдов.
    EmptyShow,
    /// Номер слайда или фигуры уже занят.
    SameNumber,
    /// Размер не положительный или координаты вне допустимых пределов формата.
    InvalidFrame,
    InvalidCrop,
    /// Заметки, показ и анимация есть только у слайдов.
    OnlySlides,
    /// Правка имеет смысл только для макета.
    OnlyLayouts,
    /// Макетом пользуются слайды.
    LayoutInUse(String),
    /// У образца должен остаться хотя бы один макет.
    LastLayout,
    /// Такой заполнитель на странице уже есть.
    HolderExists,
    /// На образце бывают только пять общих заполнителей.
    NoHolder,
    Comment(CommentError),
    /// Прежний вид примечаний не хранит отметку о решении.
    OldComments,
    /// Такая правка схеме SmartArt не подходит.
    Diagram(Phrase),
}

impl Localize for EditError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::UnknownSlide(id) => tr!(language, "нет слайда {id}", "no slide {id}"),
            Self::UnknownShape(id) => tr!(
                language,
                "на слайде нет фигуры {id}",
                "the slide has no shape {id}"
            ),
            Self::UnknownShow(id) => tr!(
                language,
                "нет произвольного показа show{id}",
                "no custom show show{id}"
            ),
            Self::SameName => language
                .pick(
                    "произвольный показ с таким названием уже есть",
                    "a custom show with this name already exists",
                )
                .to_owned(),
            Self::EmptyShow => language
                .pick(
                    "в произвольном показе нет слайдов",
                    "a custom show needs at least one slide",
                )
                .to_owned(),
            Self::UnknownParagraph(index) => tr!(
                language,
                "в фигуре нет абзаца {index}",
                "the shape has no paragraph {index}"
            ),
            Self::InvalidRange { start, end } => tr!(
                language,
                "диапазон {start}..{end} не совпадает с границами символов",
                "range {start}..{end} does not fall on character boundaries"
            ),
            Self::NoText(name) => tr!(
                language,
                "фигура «{name}» не содержит редактируемого текста",
                "shape \"{name}\" has no editable text"
            ),
            Self::Locked(text) => tr!(
                language,
                "текст «{text}» принадлежит полю или формуле и доступен только для чтения",
                "the text \"{text}\" belongs to a field or an equation and is read-only"
            ),
            Self::NoTable(name) => tr!(
                language,
                "«{name}» — не таблица",
                "\"{name}\" is not a table"
            ),
            Self::NotMerged => tr!(
                language,
                "объединить можно несколько ячеек, которые вместе составляют прямоугольник",
                "only several cells that together form a rectangle can be merged"
            ),
            Self::NoLook(name) => tr!(
                language,
                "у объекта «{name}» такое оформление не меняется",
                "this formatting cannot be applied to \"{name}\""
            ),
            Self::Foreign(name) => tr!(
                language,
                "«{name}» нельзя перенести в другую презентацию из-за неподдерживаемого типа объекта или недоступных данных",
                "\"{name}\" cannot be moved to another presentation because its type is unsupported or required data is unavailable"
            ),
            Self::UnknownPlace(at) => tr!(
                language,
                "места {at} нет: это за пределами допустимого",
                "place {at} does not exist or is out of range"
            ),
            Self::UnknownSection(number) => {
                tr!(language, "нет секции {number}", "no section {number}")
            }
            Self::NoName => tr!(
                language,
                "название не может быть пустым",
                "the name cannot be empty"
            ),
            Self::SameNumber => tr!(
                language,
                "объект с таким номером уже есть",
                "an object with this number already exists"
            ),
            Self::InvalidCrop => tr!(
                language,
                "обрезка должна оставлять видимой часть рисунка",
                "crop must leave part of the picture visible"
            ),
            Self::InvalidFrame => tr!(
                language,
                "недопустимые размеры или положение фигуры",
                "invalid shape size or position"
            ),
            Self::OnlySlides => tr!(
                language,
                "для образца и макета это недоступно, выберите слайд",
                "this is not available for masters and layouts, choose a slide"
            ),
            Self::OnlyLayouts => tr!(
                language,
                "это действие относится к макету, а не к слайду или образцу",
                "this action applies to a layout, not to a slide or a master"
            ),
            Self::LayoutInUse(name) => tr!(
                language,
                "макет «{name}» используют слайды: сначала выберите для них другой",
                "slides use the layout \"{name}\": choose another one for them first"
            ),
            Self::LastLayout => tr!(
                language,
                "у образца должен остаться хотя бы один макет",
                "a master must keep at least one layout"
            ),
            Self::HolderExists => tr!(
                language,
                "такой заполнитель здесь уже есть",
                "this placeholder is already here"
            ),
            Self::NoHolder => tr!(
                language,
                "на образце бывают только заголовок, текст, дата, колонтитул и номер",
                "a master can only have a title, text, date, footer and slide number"
            ),
            Self::Comment(error) => error.localize(language),
            Self::Diagram(reason) => reason.get(language).to_owned(),
            Self::OldComments => tr!(
                language,
                "примечания этого файла записаны в прежнем виде, в нём нет отметки о решении",
                "comments in this file use the older format, which cannot mark them as resolved"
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
