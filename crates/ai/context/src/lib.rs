//! Что видит модель ИИ и как к ней обращаются.
//!
//! Пакет не знает о сети и окне. Он собирает согласованный снимок выделения,
//! описывает запрос и договор, который выполняет любой поставщик модели.

mod context;
mod pages;
mod provider;
mod task;

pub use context::{Context, ContextError, Freshness, LIMIT, Part};
pub use pages::{Chosen, Pages};
pub use provider::{Prompt, Provider, ProviderError, Recipient};
pub use task::{Task, tasks};
