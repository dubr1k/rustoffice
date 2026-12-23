//! Виды скрытых данных, которые можно удалить.

use ro_i18n::Phrase;

/// Порядок задаёт очередь удаления: сначала принимаются исправления, потом
/// уходят целые листы и слайды, последними — сведения о файле.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trace {
    Revisions,
    Comments,
    HiddenSheets,
    HiddenLines,
    HiddenSlides,
    Notes,
    /// Фигуры целиком за краем слайда.
    Outside,
    /// Комментарии HTML в тексте Markdown.
    Remarks,
    /// Пометки на страницах PDF.
    Annotations,
    Properties,
}

/// Сколько следов одного вида нашлось.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finding {
    pub trace: Trace,
    pub count: usize,
}

impl Trace {
    pub const ALL: &'static [Self] = &[
        Self::Revisions,
        Self::Comments,
        Self::HiddenSheets,
        Self::HiddenLines,
        Self::HiddenSlides,
        Self::Notes,
        Self::Outside,
        Self::Remarks,
        Self::Annotations,
        Self::Properties,
    ];

    /// Имя в запросах CLI и MCP.
    pub fn id(self) -> &'static str {
        match self {
            Self::Revisions => "revisions",
            Self::Comments => "comments",
            Self::HiddenSheets => "hidden_sheets",
            Self::HiddenLines => "hidden_lines",
            Self::HiddenSlides => "hidden_slides",
            Self::Notes => "notes",
            Self::Outside => "outside",
            Self::Remarks => "remarks",
            Self::Annotations => "annotations",
            Self::Properties => "properties",
        }
    }

    pub fn name(self) -> Phrase {
        match self {
            Self::Revisions => Phrase::new("Исправления", "Tracked changes"),
            Self::Comments => Phrase::new("Примечания", "Comments"),
            Self::HiddenSheets => Phrase::new("Скрытые листы", "Hidden sheets"),
            Self::HiddenLines => Phrase::new("Скрытые строки и столбцы", "Hidden rows and columns"),
            Self::HiddenSlides => Phrase::new("Скрытые слайды", "Hidden slides"),
            Self::Notes => Phrase::new("Заметки к слайдам", "Speaker notes"),
            Self::Outside => Phrase::new("Фигуры за краем слайда", "Shapes outside the slide"),
            Self::Remarks => Phrase::new("Комментарии HTML", "HTML comments"),
            Self::Annotations => Phrase::new("Пометки", "Annotations"),
            Self::Properties => Phrase::new("Сведения о файле", "File details"),
        }
    }

    /// Что произойдёт при удалении, если это не видно из названия.
    pub fn effect(self) -> Option<Phrase> {
        match self {
            Self::Revisions => Some(Phrase::new(
                "Все исправления будут приняты",
                "All changes will be accepted",
            )),
            Self::HiddenSheets | Self::HiddenLines => Some(Phrase::new(
                "Формулы, которые на них ссылаются, покажут #ССЫЛКА!",
                "Formulas that refer to them will show #REF!",
            )),
            Self::Properties => Some(Phrase::new(
                "Название, автор, даты, программа и свои свойства",
                "Title, author, dates, application and custom properties",
            )),
            _ => None,
        }
    }
}
