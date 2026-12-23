//! Чем отличается запись формул в двух поколениях файлов.

use ro_calc::{MAX_COLUMNS, MAX_ROWS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// XLS: 65 536 строк и 256 столбцов.
    Biff8,
    /// XLSB: полный лист.
    Biff12,
}

impl Layout {
    pub(crate) fn rows(self) -> u32 {
        match self {
            Self::Biff8 => 0x1_0000,
            Self::Biff12 => MAX_ROWS,
        }
    }

    pub(crate) fn columns(self) -> u32 {
        match self {
            Self::Biff8 => 0x100,
            Self::Biff12 => MAX_COLUMNS,
        }
    }

    /// Байты адреса ячейки.
    pub(crate) fn cell_size(self) -> usize {
        match self {
            Self::Biff8 => 4,
            Self::Biff12 => 6,
        }
    }

    /// Байты после первого у константы-массива.
    pub(crate) fn array_padding(self) -> usize {
        match self {
            Self::Biff8 => 7,
            Self::Biff12 => 14,
        }
    }

    /// Наибольший номер встроенной функции. Более новые записываются по имени.
    pub(crate) fn last_function(self) -> u16 {
        match self {
            Self::Biff8 => 0x017A,
            Self::Biff12 => 0x01E4,
        }
    }

    /// Наибольшая длина токенов формулы.
    pub(crate) fn max_tokens(self) -> usize {
        match self {
            Self::Biff8 => 1800,
            Self::Biff12 => 16_384,
        }
    }
}
