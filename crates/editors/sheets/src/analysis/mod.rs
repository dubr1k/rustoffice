//! Запросы Power Query и модель данных книги: определения, источники, расчёт
//! и вывод на лист.
//!
//! Язык M вычисляет `ro-mashup`, DAX — `ro-model`. Здесь они получают ячейки
//! книги, а их ответы становятся обычными отменяемыми правками.

mod cube;
mod grid;
mod host;
mod load;
mod model;
mod query;

pub use cube::CubeLink;
pub(crate) use cube::ModelCube;
pub(crate) use grid::scalar as model_value;
pub use grid::{Look, QueryGrid};
pub use host::{NoAccess, QueryAccess};
pub use load::Loaded;
pub(crate) use load::mark;
pub use model::ModelRefresh;
pub use query::QueryRun;

use ro_i18n::{Language, Phrase};

use crate::{DataSources, EditError, Operation, SheetsTransaction, Workbook};

const CANCELLED: Phrase = Phrase::new("расчёт отменён", "the evaluation was cancelled");

pub(crate) fn mashup_error(fault: &ro_mashup::Fault) -> EditError {
    EditError::Analysis {
        russian: fault.message(Language::Russian).to_owned(),
        english: fault.message(Language::English).to_owned(),
    }
}

pub(crate) fn model_error(fault: &ro_model::Fault) -> EditError {
    EditError::Analysis {
        russian: fault.message(Language::Russian).to_owned(),
        english: fault.message(Language::English).to_owned(),
    }
}

fn explained(russian: impl Into<String>, english: impl Into<String>) -> EditError {
    EditError::Analysis {
        russian: russian.into(),
        english: english.into(),
    }
}

impl Workbook {
    /// Заменяет описание источников одной правкой.
    fn change_sources(
        &self,
        label: Phrase,
        change: impl FnOnce(&mut DataSources),
    ) -> SheetsTransaction {
        let mut sources = (*self.sources).clone();
        change(&mut sources);
        SheetsTransaction::single(label, Operation::SetSources(sources.into()))
    }
}
