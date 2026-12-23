//! Сборка LaTeX в текстовый документ.
//!
//! Исходник читается так же, как его читает TeX: знак за знаком, с раскрытием
//! команд, которые задал сам документ. Результат — [`Manuscript`], который
//! дальше проходит обычную вёрстку Writer. Команды, которые обращаются к
//! системе, файлам вне проекта и другим программам, не выполняются.

mod algorithm;
mod args;
mod branch;
mod chemistry;
mod cite;
mod color;
mod count;
mod define;
mod engine;
mod faces;
mod files;
mod floats;
mod flow;
mod formula;
mod lists;
mod measure;
mod mouth;
mod notice;
mod page;
mod pictures;
mod refs;
mod structure;
mod styles;
mod table;
mod terms;
mod text;
mod token;
mod units;
mod words;

use ro_latex::{Absent, Shelf};
use ro_manuscript::Manuscript;

pub use engine::Contents;
pub use notice::{Notice, NoticeKind};
pub use token::Place;

use engine::Engine;
use refs::{Known, Labels};

/// Больше раз номера ссылок не уточняются.
const MAX_PASSES: usize = 3;

/// Откуда берутся файлы проекта.
pub trait Supply: Shelf {
    /// Рисунок или другой файл целиком.
    fn bytes(&self, path: &str) -> Option<Vec<u8>>;

    /// Рисует первую страницу PDF. `None` — рисовать нечем.
    fn page(&self, _data: &[u8]) -> Option<DrawnPage> {
        None
    }
}

/// Страница PDF в виде изображения. Размер — в пунктах TeX.
pub struct DrawnPage {
    pub data: Vec<u8>,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Год, месяц и день для `\today`.
    pub today: (i32, u8, u8),
}

/// Собранный документ.
#[derive(Debug, Clone, PartialEq)]
pub struct Composed {
    pub manuscript: Manuscript,
    pub notices: Vec<Notice>,
    /// Прочитанные файлы. Первый — главный.
    pub files: Vec<String>,
    /// Места в исходнике: их номера хранят абзацы документа.
    pub places: Vec<Place>,
    /// Перед какими блоками документа стоят оглавление и списки подписей.
    pub contents: Vec<(usize, Contents)>,
}

/// Собирает документ с этим главным файлом.
pub fn compose(main: &str, supply: &dyn Supply, options: &Options) -> Result<Composed, Absent> {
    let text = supply.read(main)?;
    let mut known = Known::default();
    let mut pass = 1;
    loop {
        let mut engine = Engine::new(supply, options, Labels::new(&known));
        engine.document(main, &text);
        let is_stale = engine.labels.is_stale();
        if !is_stale || pass == MAX_PASSES || engine.is_endless() {
            return Ok(engine.finish());
        }
        let found = std::mem::take(&mut engine.labels.found);
        drop(engine);
        known = found;
        pass += 1;
    }
}
