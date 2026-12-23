//! Общие границы таблицы. Границы отдельных ячеек сохраняем без изменений.

use crate::{Document, EditError, Operation, Table, WriterTransaction};
use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BorderSide {
    Top,
    Left,
    Bottom,
    Right,
    Horizontal,
    Vertical,
}

impl BorderSide {
    pub const ALL: [Self; 6] = [
        Self::Top,
        Self::Left,
        Self::Bottom,
        Self::Right,
        Self::Horizontal,
        Self::Vertical,
    ];
}

/// Цвет RGB (None означает автоматический), толщина в восьмых долях пункта.
/// У тематических и нестандартных линий сохраняем исходные атрибуты.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BorderStyle {
    pub color: Option<[u8; 3]>,
    pub eighths: u8,
    pub protected: bool,
}

impl Default for BorderStyle {
    fn default() -> Self {
        Self {
            color: None,
            eighths: 4,
            protected: false,
        }
    }
}

/// Прямое оформление рамки и всех внутренних линий таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum TableBorders {
    #[default]
    Inherited,
    Visible,
    Hidden,
    /// Видимость в порядке BorderSide::ALL.
    Mixed([bool; 6]),
    /// Неполные наборы и сложные линии сохраняются без изменений.
    Custom,
}

impl TableBorders {
    pub fn from_sides(sides: [bool; 6]) -> Self {
        match sides {
            [true, true, true, true, true, true] => Self::Visible,
            [false, false, false, false, false, false] => Self::Hidden,
            _ => Self::Mixed(sides),
        }
    }

    pub fn side(self, side: BorderSide) -> Option<bool> {
        match self {
            Self::Mixed(sides) => Some(sides[side as usize]),
            _ => self.visible(),
        }
    }

    pub fn visible(self) -> Option<bool> {
        match self {
            Self::Visible => Some(true),
            Self::Hidden => Some(false),
            Self::Inherited | Self::Custom | Self::Mixed(_) => None,
        }
    }
}

impl Table {
    pub fn can_set_borders(&self) -> bool {
        self.is_regular() && !self.border_overrides && self.borders != TableBorders::Custom
    }
}

impl Document {
    /// Явное оформление заодно включает выбранную линию. Обе правки отменяются вместе.
    pub fn style_border(
        &self,
        number: usize,
        side: BorderSide,
        color: Option<[u8; 3]>,
        eighths: Option<u8>,
    ) -> Result<WriterTransaction, EditError> {
        let mut edit = self.set_border(number, Some(side), true)?;
        let old = self.tables[number].border_styles[side as usize];
        if old.protected
            || eighths.is_some_and(|v| !(2..=96).contains(&v))
            || (color.is_none() && eighths.is_none())
        {
            return Err(EditError::Structure(Phrase::new(
                "Для простой линии задайте цвет или толщину от 0,25 до 12 пт",
                "Set a color or width of 0.25 to 12 pt for a simple line",
            )));
        }
        let style = BorderStyle {
            color: color.or(old.color),
            eighths: eighths.unwrap_or(old.eighths),
            protected: false,
        };
        if style != old {
            edit.operations
                .push(Operation::BorderStyle(number, side, style));
        }
        Ok(edit)
    }

    pub fn set_table_borders(
        &self,
        number: usize,
        visible: bool,
    ) -> Result<WriterTransaction, EditError> {
        self.set_border(number, None, visible)
    }

    pub fn set_border(
        &self,
        number: usize,
        side: Option<BorderSide>,
        visible: bool,
    ) -> Result<WriterTransaction, EditError> {
        let table = self.regular_table(number)?;
        if !table.can_set_borders() {
            return Err(EditError::Structure(Phrase::new(
                "У таблицы, строк или ячеек особые границы. Изменить их все сразу нельзя",
                "Custom table, row or cell borders cannot be changed together",
            )));
        }
        let label = Phrase::new("Границы таблицы", "Table borders");
        let value = if let Some(side) = side {
            if table.borders == TableBorders::Inherited {
                return Err(EditError::Structure(Phrase::new(
                    "Сначала задайте все границы таблицы",
                    "Set all table borders first",
                )));
            }
            TableBorders::from_sides(BorderSide::ALL.map(|s| {
                if s == side {
                    visible
                } else {
                    table.borders.side(s).unwrap_or(false)
                }
            }))
        } else if visible {
            TableBorders::Visible
        } else {
            TableBorders::Hidden
        };
        if table.borders == value {
            return Ok(WriterTransaction::new(label, Vec::new()));
        }
        Ok(WriterTransaction::single(
            label,
            Operation::TableBorders(number, value),
        ))
    }
}
