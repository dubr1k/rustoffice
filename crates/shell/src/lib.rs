//! Окно приложения без графики.
//!
//! Здесь решается, какой документ получит команду и что она значит для его
//! редактора. Рисует окно отдельный пакет, поэтому поведение вкладок
//! проверяется обычными тестами.

pub mod actions;
mod appearance;
mod command;
mod export;
mod files;
pub mod find;
pub mod menu;
mod outline;
pub mod spelling;
mod summary;
mod tab;
pub mod versions;
mod window;

pub use actions::{Action, Align, Line, ListKind, SlideAction, TextState};
pub use appearance::{Interface, Panel, Panels, Theme};
pub use command::{Command, Entry, ExportFormat, Keys, catalog, search, shortcut};
pub use export::{PageExport, create, store, store_export};
pub use files::{Loaded, Recovery, Refusal, SaveJob, Saved, blank, from_template, load, save};
pub use outline::{Jump, OutlineItem, jump, outline};
pub use summary::{sheet_summary, summary, word_count};
pub use tab::{Source, Tab, TabId, Target};
pub use window::{Lost, Window};
