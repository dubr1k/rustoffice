//! Окно RustOffice by dubr1k.
//!
//! Пакет собирает редакторы, панели и фоновую работу в одно приложение.
//! Правила вкладок и команд лежат в `ro-shell`, рисование документов — в
//! пакетах `ro-*-view`.

mod agents;
mod app;
mod assistant;
mod bar;
mod borders;
mod brand;
mod buttons;
mod clipboard;
mod closing;
mod coediting;
mod composition;
mod details;
mod dialogs;
mod difference;
mod dispatch;
mod export;
mod fields;
mod files;
mod finder;
#[cfg(not(target_os = "macos"))]
mod fit;
mod history;
mod icon;
mod inspector;
#[cfg(not(target_os = "macos"))]
pub mod instance;
mod jobs;
mod joining;
mod keys;
mod landmarks;
pub mod launch;
mod layout;
mod library;
mod linked_books;
#[cfg(target_os = "macos")]
mod macos;
mod macros;
mod mailing;
mod menu;
mod moving;
mod notes;
mod pages;
mod palette;
mod papers;
mod passwords;
mod pdf_show;
mod picture;
mod popover;
mod present;
mod printing;
mod proofer;
mod recognize;
mod recording;
mod recovery;
mod redaction;
mod request;
mod rereading;
mod review;
mod scanning;
mod settings;
mod settle;
mod shared;
mod side;
mod stamps;
mod start;
mod status;
mod swatches;
mod templates;
mod toolbar;
mod tracks;
mod typesetting;
mod updates;
mod views;
mod what_if;
mod windows;
mod word_count;
mod words;

pub use app::{App, FramePhase, Start};
pub use icon::window_icon;
pub use windows::{Windows, frame};
