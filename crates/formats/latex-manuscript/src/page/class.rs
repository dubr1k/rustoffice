//! Классы документов и их настройки.

use crate::engine::Engine;
use crate::token::Token;

type Options = [(String, Option<Vec<Token>>)];

/// Классы, устроенные как `article`.
const ARTICLES: [&str; 14] = [
    "article",
    "extarticle",
    "scrartcl",
    "amsart",
    "IEEEtran",
    "llncs",
    "elsarticle",
    "revtex4-1",
    "revtex4-2",
    "acmart",
    "proc",
    "minimal",
    "standalone",
    "ncc",
];
const BOOKS: [&str; 9] = [
    "book",
    "report",
    "extbook",
    "extreport",
    "scrbook",
    "scrreprt",
    "memoir",
    "amsbook",
    "disser",
];

/// Команды, без которых не работает ни один класс.
const COMMON: &str = include_str!("common.tex");
const ARTICLE: &str = include_str!("article.tex");
const BOOK: &str = include_str!("book.tex");

impl Engine<'_> {
    /// Готовит команды и размеры класса.
    pub(crate) fn class(&mut self, name: &str, options: &Options) {
        let is_book = BOOKS.contains(&name);
        if !is_book && !ARTICLES.contains(&name) && !name.is_empty() {
            self.unknown_class(name);
        }
        let has = |wanted: &str| {
            let mut all = options.iter();
            all.any(|(key, value)| key == wanted && value.is_none())
        };
        self.page.has_chapters = is_book;
        self.page.has_title_page = (is_book && !has("notitlepage")) || has("titlepage");
        self.faces.base = match name {
            "scrartcl" | "scrreprt" | "scrbook" => 11.0,
            "revtex4-2" | "revtex4-1" | "IEEEtran" => 10.0,
            "disser" => 14.0,
            _ => 10.0,
        };
        for (key, value) in options {
            let value = value.as_deref().map(crate::token::source);
            let size = match (key.as_str(), &value) {
                ("fontsize", Some(value)) => value.as_str(),
                (key, None) => key,
                _ => "",
            };
            let size = size.strip_suffix("pt").and_then(|own| own.parse().ok());
            if let Some(size) = size.filter(|size| (6.0..=40.0).contains(size)) {
                self.faces.base = size;
            }
            if value.is_none() {
                self.speak(key);
            }
        }
        self.define_from(COMMON);
        self.define_from(if is_book { BOOK } else { ARTICLE });
        self.set("secnumdepth", if is_book { 2 } else { 3 });
        self.set("tocdepth", if is_book { 2 } else { 3 });
        let is_double = has("twocolumn") || matches!(name, "IEEEtran" | "revtex4-2");
        self.page.columns = if is_double { 2 } else { 1 };
        self.page.is_landscape = has("landscape");
        let paper = options
            .iter()
            .find_map(|(key, _)| super::geometry::paper(key));
        let paper = paper.unwrap_or(super::geometry::A4);
        self.set_paper(paper);
    }
}
