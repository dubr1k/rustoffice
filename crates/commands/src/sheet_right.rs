//! Что защита листа оставляет разрешённым.

use ro_sheets::SheetRight;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AllowedAction {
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

impl AllowedAction {
    const ALL: [(Self, SheetRight); 15] = [
        (Self::SelectLocked, SheetRight::SelectLocked),
        (Self::SelectUnlocked, SheetRight::SelectUnlocked),
        (Self::FormatCells, SheetRight::FormatCells),
        (Self::FormatColumns, SheetRight::FormatColumns),
        (Self::FormatRows, SheetRight::FormatRows),
        (Self::InsertColumns, SheetRight::InsertColumns),
        (Self::InsertRows, SheetRight::InsertRows),
        (Self::InsertLinks, SheetRight::InsertLinks),
        (Self::DeleteColumns, SheetRight::DeleteColumns),
        (Self::DeleteRows, SheetRight::DeleteRows),
        (Self::Sort, SheetRight::Sort),
        (Self::Filter, SheetRight::Filter),
        (Self::Pivots, SheetRight::Pivots),
        (Self::Objects, SheetRight::Objects),
        (Self::Scenarios, SheetRight::Scenarios),
    ];

    pub(crate) fn right(self) -> Option<SheetRight> {
        let mut known = Self::ALL.into_iter();
        known.find(|(own, _)| *own == self).map(|(_, right)| right)
    }

    pub(crate) fn of(right: SheetRight) -> Option<Self> {
        let mut known = Self::ALL.into_iter();
        known.find(|(_, own)| *own == right).map(|(own, _)| own)
    }
}
