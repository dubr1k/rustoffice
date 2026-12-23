//! Запуск макросов VBA над документом.
//!
//! Код работает с черновиком через те же операции, что окно, CLI и MCP, а
//! документ получает готовый итог одним шагом отмены. Разрешение на запуск
//! спрашивает окно: сам пакет ничего не начинает.

mod color;
mod constants;
mod desk;
mod errand;
mod excel;
mod form;
mod given;
mod occasion;
mod power_point;
mod properties;
mod record;
mod stage;
mod suite;
mod watch;
mod word;

pub use desk::Desk;
pub use errand::{Errand, Outcome, Stopped};
pub use form::{Act, Deed, Item, Pane, Shown};
pub use occasion::{Handlers, Occasion};
pub use record::{Recorded, Recorder, Recording, Written};
pub use ro_basic::{Call, InputBox, MessageBox, Paused, Reached, Watched};
pub use watch::Watch;
