//! Сеанс документа: ревизии, транзакции, отмена и повтор.
//!
//! Сеанс ничего не знает о типах редакторов. Модель сообщает, как применить
//! операцию и чем её отменить, а сеанс отвечает за порядок и атомарность. Он же ведёт журнал правок и
//! сводит одновременные правки нескольких участников.

mod history;
mod ids;
mod joint;
mod journal;
mod model;

pub use history::{Mark, MergeKey, Played, Session, Snapshot, Tape, Transaction};
pub use ids::{DocumentId, Revision};
pub use joint::{
    Action, Batch, Carried, Clash, Concurrent, Held, JointError, Lane, Loss, Order, Places,
    Received, Record, Replacement, Step, merged, merged_value, splice,
};
pub use journal::{Author, Deed, Event};
pub use model::Model;
