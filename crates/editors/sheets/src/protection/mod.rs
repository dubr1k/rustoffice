//! Защита листа и структуры книги: что можно менять, пока её не сняли.
//! Это договорённость между людьми, а не шифрование: содержимое файла открыто.

mod guard;

use std::collections::BTreeSet;

use ro_calc::{CellKey, SheetId};
use ro_i18n::Phrase;
use ro_protection::Lock;

use crate::{EditError, Operation, SheetsTransaction, Workbook};

/// Почему состав книги и имена листов закрыты.
pub(crate) const STRUCTURE: Phrase = Phrase::new("защита структуры книги", "workbook protection");

/// Что защита листа может разрешить.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum SheetRight {
    SelectLocked,
    SelectUnlocked,
    FormatCells,
    FormatColumns,
    FormatRows,
    InsertColumns,
    InsertRows,
    InsertLinks,
    DeleteColumns,
    DeleteRows,
    Sort,
    Filter,
    Pivots,
    Objects,
    Scenarios,
}

impl SheetRight {
    pub const ALL: [Self; 15] = [
        Self::SelectLocked,
        Self::SelectUnlocked,
        Self::FormatCells,
        Self::FormatColumns,
        Self::FormatRows,
        Self::InsertColumns,
        Self::InsertRows,
        Self::InsertLinks,
        Self::DeleteColumns,
        Self::DeleteRows,
        Self::Sort,
        Self::Filter,
        Self::Pivots,
        Self::Objects,
        Self::Scenarios,
    ];

    pub fn label(self) -> Phrase {
        match self {
            Self::SelectLocked => Phrase::new("выделение закрытых ячеек", "selecting locked cells"),
            Self::SelectUnlocked => {
                Phrase::new("выделение открытых ячеек", "selecting unlocked cells")
            }
            Self::FormatCells => Phrase::new("формат ячеек", "formatting cells"),
            Self::FormatColumns => Phrase::new("ширина и скрытие столбцов", "formatting columns"),
            Self::FormatRows => Phrase::new("высота и скрытие строк", "formatting rows"),
            Self::InsertColumns => Phrase::new("вставка столбцов", "inserting columns"),
            Self::InsertRows => Phrase::new("вставка строк", "inserting rows"),
            Self::InsertLinks => Phrase::new("гиперссылки", "hyperlinks"),
            Self::DeleteColumns => Phrase::new("удаление столбцов", "deleting columns"),
            Self::DeleteRows => Phrase::new("удаление строк", "deleting rows"),
            Self::Sort => Phrase::new("сортировка", "sorting"),
            Self::Filter => Phrase::new("фильтр", "filtering"),
            Self::Pivots => Phrase::new("сводные таблицы", "pivot tables"),
            Self::Objects => Phrase::new(
                "рисунки, диаграммы и примечания",
                "pictures, charts and comments",
            ),
            Self::Scenarios => Phrase::new("сценарии", "scenarios"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SheetProtection {
    pub rights: BTreeSet<SheetRight>,
    /// Без пароля защиту снимает любой.
    pub lock: Option<Lock>,
}

impl SheetProtection {
    /// Что Excel предлагает разрешить по умолчанию.
    pub fn usual_rights() -> BTreeSet<SheetRight> {
        [SheetRight::SelectLocked, SheetRight::SelectUnlocked].into()
    }
}

/// Запрет менять состав, порядок, видимость и имена листов.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct BookProtection {
    pub lock: Option<Lock>,
}

const PROTECT: Phrase = Phrase::new("Защита листа", "Protect sheet");
const UNPROTECT: Phrase = Phrase::new("Снятие защиты листа", "Unprotect sheet");
const PROTECT_BOOK: Phrase = Phrase::new("Защита структуры книги", "Protect workbook structure");
const UNPROTECT_BOOK: Phrase = Phrase::new(
    "Снятие защиты структуры книги",
    "Unprotect workbook structure",
);

fn open(lock: Option<&Lock>, password: &str) -> Result<(), EditError> {
    match lock.map(|lock| lock.accepts(password)) {
        None | Some(Some(true)) => Ok(()),
        Some(Some(false)) => Err(EditError::WrongPassword),
        Some(None) => Err(EditError::UncheckedPassword),
    }
}

impl Workbook {
    pub fn protection(&self, sheet: SheetId) -> Option<&SheetProtection> {
        self.layout(sheet)?.protection.as_ref()
    }

    /// Разрешает ли защита листа это действие.
    pub fn is_allowed(&self, sheet: SheetId, right: SheetRight) -> bool {
        let known = self.protection(sheet);
        known.is_none_or(|known| known.rights.contains(&right))
    }

    /// Закрыта ли ячейка от правки защитой листа.
    pub fn is_locked(&self, key: CellKey) -> bool {
        self.protection(key.sheet).is_some() && self.format(key).is_locked
    }

    /// Отказ начать правку закрытой ячейки.
    pub fn check_cell(&self, key: CellKey) -> Result<(), EditError> {
        match self.is_locked(key) {
            true => Err(EditError::Protected(guard::CELLS)),
            false => Ok(()),
        }
    }

    /// Скрывает ли защита формулу ячейки.
    pub fn hides_formula(&self, key: CellKey) -> bool {
        self.protection(key.sheet).is_some()
            && self.format(key).hides_formula
            && self.book.formula(key).is_some()
    }

    /// Ставит защиту. Действующую сначала снимают.
    pub fn protect_sheet(
        &self,
        sheet: SheetId,
        protection: SheetProtection,
    ) -> Result<SheetsTransaction, EditError> {
        if self.protection(sheet).is_some() {
            return Err(EditError::AlreadyProtected);
        }
        let protection = Some(Box::new(protection));
        let operation = Operation::ProtectSheet { sheet, protection };
        Ok(SheetsTransaction::single(PROTECT, operation))
    }

    pub fn unprotect_sheet(
        &self,
        sheet: SheetId,
        password: &str,
    ) -> Result<SheetsTransaction, EditError> {
        let Some(known) = self.protection(sheet) else {
            return Ok(SheetsTransaction::new(UNPROTECT, Vec::new()));
        };
        open(known.lock.as_ref(), password)?;
        let operation = Operation::ProtectSheet {
            sheet,
            protection: None,
        };
        Ok(SheetsTransaction::single(UNPROTECT, operation))
    }

    pub fn protect_structure(&self, lock: Option<Lock>) -> Result<SheetsTransaction, EditError> {
        if self.protection.is_some() {
            return Err(EditError::AlreadyProtected);
        }
        let operation = Operation::ProtectStructure(Some(Box::new(BookProtection { lock })));
        Ok(SheetsTransaction::single(PROTECT_BOOK, operation))
    }

    pub fn unprotect_structure(&self, password: &str) -> Result<SheetsTransaction, EditError> {
        let Some(known) = &self.protection else {
            return Ok(SheetsTransaction::new(UNPROTECT_BOOK, Vec::new()));
        };
        open(known.lock.as_ref(), password)?;
        let operation = Operation::ProtectStructure(None);
        Ok(SheetsTransaction::single(UNPROTECT_BOOK, operation))
    }

    pub(crate) fn apply_protection(
        &mut self,
        sheet: SheetId,
        protection: Option<&SheetProtection>,
    ) -> Result<Operation, EditError> {
        let known = &mut self.sheet_layout(sheet)?.protection;
        let before = std::mem::replace(known, protection.cloned());
        Ok(Operation::ProtectSheet {
            sheet,
            protection: before.map(Box::new),
        })
    }

    pub(crate) fn apply_book_protection(
        &mut self,
        protection: Option<&BookProtection>,
    ) -> Operation {
        let before = std::mem::replace(&mut self.protection, protection.cloned());
        Operation::ProtectStructure(before.map(Box::new))
    }
}
