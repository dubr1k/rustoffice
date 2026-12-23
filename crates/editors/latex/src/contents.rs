//! Что есть в одном файле: разделы, метки, ссылки и подключённые файлы.

use std::ops::Range;

use crate::token::TokenKind;
use crate::{Code, Problem, ProblemKind, bibliography, nesting, plain};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// 0 — часть, 1 — глава, 2 — раздел и так далее до 6.
    pub level: u8,
    pub is_numbered: bool,
    /// Название без команд.
    pub title: String,
    /// Команда вместе с названием.
    pub range: Range<usize>,
    /// Название в исходнике.
    pub inner: Range<usize>,
}

/// Имя и его место в исходнике.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub range: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// Часть текста: `\input`, `\include`, `\subfile`.
    Text,
    Bibliography,
    Picture,
    /// Стиль или класс. Файла рядом может не быть: тогда он из поставки TeX.
    Style,
    /// Код из файла: `\lstinputlisting`, `\verbatiminput`.
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLink {
    pub kind: FileKind,
    /// Путь, как он записан в исходнике.
    pub address: String,
    pub range: Range<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    pub sections: Vec<Section>,
    pub labels: Vec<Named>,
    /// Метки, на которые ссылается текст.
    pub references: Vec<Named>,
    pub citations: Vec<Named>,
    /// Источники: записи BIB и `\bibitem`.
    pub entries: Vec<Named>,
    pub files: Vec<FileLink>,
    /// Папки рисунков из `\graphicspath`.
    pub folders: Vec<String>,
    /// Главный файл, названный в самом тексте.
    pub root: Option<String>,
    /// Есть ли `\documentclass`: с такого файла начинается проект.
    pub has_class: bool,
    pub problems: Vec<Problem>,
}

/// Уровень раздела по имени команды.
pub(crate) fn level(name: &str) -> Option<u8> {
    Some(match name {
        "part" => 0,
        "chapter" => 1,
        "section" => 2,
        "subsection" => 3,
        "subsubsection" => 4,
        "paragraph" => 5,
        "subparagraph" => 6,
        _ => return None,
    })
}

const REFERENCES: [&str; 13] = [
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "nameref",
    "vref",
    "vpageref",
    "cref",
    "Cref",
    "cpageref",
    "labelcref",
    "ref*",
    "fullref",
];

/// Команды ссылок на литературу из BibTeX, natbib и biblatex.
pub(crate) const CITATIONS: [&str; 17] = [
    "cite",
    "citep",
    "citet",
    "citealp",
    "citealt",
    "citeauthor",
    "citeyear",
    "citeyearpar",
    "parencite",
    "textcite",
    "footcite",
    "autocite",
    "supercite",
    "smartcite",
    "fullcite",
    "footfullcite",
    "nocite",
];

/// Начинается ли файл с класса документа. До него бывают только примечания и
/// служебные команды.
pub fn is_document(head: &[u8]) -> bool {
    let head = String::from_utf8_lossy(head);
    let lines = head.trim_start_matches('\u{FEFF}').lines().map(str::trim);
    let mut lines = lines.filter(|line| !line.is_empty() && !line.starts_with('%'));
    let is_service = |line: &str| {
        let known = [
            "\\RequirePackage",
            "\\PassOptionsToPackage",
            "\\DocumentMetadata",
        ];
        known.iter().any(|own| line.starts_with(own))
    };
    let first = lines.find(|line| !is_service(line));
    first.is_some_and(|line| {
        line.starts_with("\\documentclass") || line.starts_with("\\documentstyle")
    })
}

/// Разбирает файл LaTeX или список литературы.
pub fn contents(text: &str) -> Contents {
    if bibliography::is_bibliography(text) {
        return listed(text);
    }
    let code = Code::new(text);
    let mut output = Contents {
        root: magic(text),
        ..Contents::default()
    };
    nesting::check(&code, &mut output.problems);
    let mut scan = Scan {
        code: &code,
        output: &mut output,
        has_body: false,
    };
    scan.run();
    let has_body = scan.has_body;
    if output.has_class && !has_body {
        let class = text.find("\\documentclass").unwrap_or(0);
        output.problems.push(Problem {
            kind: ProblemKind::NoDocument,
            range: class..class,
        });
    }
    output.problems.sort_by_key(|problem| problem.range.start);
    output
}

fn listed(text: &str) -> Contents {
    let read = bibliography::read(text);
    let entries = read.entries.into_iter();
    Contents {
        entries: entries
            .map(|entry| Named {
                name: entry.key,
                range: entry.place,
            })
            .collect(),
        problems: read.problems,
        ..Contents::default()
    }
}

/// Строка `% !TEX root = main.tex` в начале файла. Её понимают все редакторы.
fn magic(text: &str) -> Option<String> {
    let comments = text.lines().take(20).map(str::trim);
    let mut comments = comments.filter_map(|line| line.strip_prefix('%'));
    comments.find_map(|line| {
        let line = line.trim_start_matches(['%', ' ']);
        let head = line.get(..5)?;
        let rest = head.eq_ignore_ascii_case("!tex ").then(|| &line[5..])?;
        let rest = rest.trim_start().strip_prefix("root")?;
        let path = rest.trim_start().strip_prefix('=')?.trim();
        (!path.is_empty()).then(|| path.to_owned())
    })
}

struct Scan<'a, 'b> {
    code: &'b Code<'a>,
    output: &'b mut Contents,
    has_body: bool,
}

impl Scan<'_, '_> {
    fn run(&mut self) {
        let code = self.code;
        let mut index = 0;
        while index < code.tokens().len() {
            if let Some(next) = nesting::after_definition(code, index) {
                index = next.max(index + 1);
                continue;
            }
            let Some(name) = code.command(index) else {
                index += 1;
                continue;
            };
            if name == "iffalse" {
                index = self.hidden(index + 1);
                continue;
            }
            if name == "end"
                && let Some((own, _)) = code.group(index + 1)
                && code.slice(own).trim() == "document"
            {
                return;
            }
            self.command(name, index);
            index += 1;
        }
    }

    /// Номер знака после `\fi`, который закрывает `\iffalse`.
    fn hidden(&self, mut index: usize) -> usize {
        let mut depth = 1;
        while index < self.code.tokens().len() {
            match self.code.command(index) {
                Some("fi") => depth -= 1,
                // `\ifthenelse` и `\iff` условий не открывают.
                Some(name) if name.starts_with("if") => {
                    depth += usize::from(!matches!(name, "iff" | "ifthenelse"));
                }
                _ => {}
            }
            index += 1;
            if depth == 0 {
                break;
            }
        }
        index
    }

    /// Обязательный аргумент после необязательных.
    fn argument(&self, index: usize) -> Option<(Range<usize>, usize)> {
        let (_, mut next) = self.code.star(index);
        while let Some((_, after)) = self.code.option(next) {
            next = after;
        }
        self.code.group(next)
    }

    fn command(&mut self, name: &str, index: usize) {
        if let Some(level) = level(name) {
            return self.section(level, index);
        }
        if REFERENCES.contains(&name) {
            let found = self.names(index);
            return self.output.references.extend(found);
        }
        if CITATIONS.contains(&name.to_lowercase().as_str()) {
            let found = self.names(index).into_iter();
            // `\nocite{*}` берёт весь список.
            let found = found.filter(|one| one.name != "*");
            return self.output.citations.extend(found);
        }
        match name {
            "label" => {
                let found = self.names(index);
                self.output.labels.extend(found);
            }
            "bibitem" => {
                let found = self.names(index);
                self.output.entries.extend(found);
            }
            "input" | "include" | "subfile" | "subfileinclude" => {
                if !self.files(FileKind::Text, index) {
                    self.bare(index + 1);
                }
            }
            "import" | "subimport" | "includefrom" | "subincludefrom" => self.imported(index),
            "bibliography" | "addbibresource" => {
                self.files(FileKind::Bibliography, index);
            }
            "includegraphics" => {
                self.files(FileKind::Picture, index);
            }
            "lstinputlisting" | "verbatiminput" => {
                self.files(FileKind::Code, index);
            }
            "usepackage" | "RequirePackage" => {
                self.files(FileKind::Style, index);
            }
            "documentclass" => self.class(index),
            "graphicspath" => self.folders(index),
            "begin" => {
                let own = self.code.group(index + 1);
                self.has_body |= own.is_some_and(|(own, _)| self.code.slice(own) == "document");
            }
            _ => {}
        }
    }

    fn section(&mut self, level: u8, index: usize) {
        let (is_star, next) = self.code.star(index + 1);
        let short = self.code.option(next);
        let next = short.as_ref().map_or(next, |(_, next)| *next);
        let Some((title, _)) = self.code.group(next) else {
            return;
        };
        let inner = self.code.place(title.clone());
        let start = self.code.place(index..index + 1).start;
        self.output.sections.push(Section {
            level,
            is_numbered: !is_star,
            title: plain(self.code, title),
            range: start..inner.end + 1,
            inner,
        });
    }

    /// Имена через запятую вместе с местами.
    fn names(&self, index: usize) -> Vec<Named> {
        let Some((inside, _)) = self.argument(index + 1) else {
            return Vec::new();
        };
        let place = self.code.place(inside);
        split(self.code.text, place)
            .into_iter()
            // Имя, которое соберёт другая команда, заранее не известно.
            .filter(|one| !one.name.contains(['#', '\\', '{', '\n']))
            .collect()
    }

    fn files(&mut self, kind: FileKind, index: usize) -> bool {
        let Some((inside, _)) = self.argument(index + 1) else {
            return false;
        };
        let place = self.code.place(inside);
        let found = match kind {
            // В именах этих файлов запятая — обычный знак.
            FileKind::Text | FileKind::Picture | FileKind::Code => {
                named(self.code.text, place).into_iter().collect()
            }
            FileKind::Bibliography | FileKind::Style => split(self.code.text, place),
        };
        for one in found {
            self.link(kind, one);
        }
        true
    }

    fn link(&mut self, kind: FileKind, one: Named) {
        if one.name.contains(['#', '\\', '\n']) {
            return;
        }
        self.output.files.push(FileLink {
            kind,
            address: one.name.trim_matches('"').to_owned(),
            range: one.range,
        });
    }

    /// `\input имя` без скобок.
    fn bare(&mut self, index: usize) {
        let start = self.code.skip(index);
        let mut end = start;
        while matches!(self.code.kind(end), Some(TokenKind::Text | TokenKind::Sub)) {
            end += 1;
        }
        let place = self.code.place(start..end);
        if let Some(one) = named(self.code.text, place) {
            self.link(FileKind::Text, one);
        }
    }

    /// `\import{папка/}{файл}`.
    fn imported(&mut self, index: usize) {
        let Some((folder, next)) = self.argument(index + 1) else {
            return;
        };
        let Some((file, _)) = self.code.group(next) else {
            return;
        };
        let folder = self.code.slice(folder).trim().trim_end_matches('/');
        let place = self.code.place(file);
        if let Some(one) = named(self.code.text, place) {
            let name = match folder {
                "" | "." => one.name,
                folder => format!("{folder}/{}", one.name),
            };
            self.link(FileKind::Text, Named { name, ..one });
        }
    }

    fn class(&mut self, index: usize) {
        self.output.has_class = true;
        let option = self.code.option(index + 1);
        let next = option.as_ref().map_or(index + 1, |(_, next)| *next);
        let Some((class, _)) = self.code.group(next) else {
            return;
        };
        if self.code.slice(class).trim() == "subfiles" {
            // Часть проекта, которую можно собрать и отдельно.
            let main = option.map(|(own, _)| self.code.slice(own).trim());
            if let Some(main) = main.filter(|main| !main.is_empty()) {
                self.output.root.get_or_insert_with(|| main.to_owned());
            }
            return;
        }
        self.files(FileKind::Style, index);
    }

    fn folders(&mut self, index: usize) {
        let Some((inside, _)) = self.argument(index + 1) else {
            return;
        };
        let mut at = inside.start;
        while at < inside.end {
            let Some((folder, next)) = self.code.group(at) else {
                break;
            };
            let folder = self.code.slice(folder).trim();
            self.output.folders.push(folder.to_owned());
            at = next;
        }
    }
}

fn split(text: &str, place: Range<usize>) -> Vec<Named> {
    let mut start = place.start;
    let parts = text[place].split(',').map(|part| {
        let range = start..start + part.len();
        start = range.end + 1;
        range
    });
    parts.filter_map(|range| named(text, range)).collect()
}

/// Имя без пробелов по краям. Пустого не бывает.
fn named(text: &str, range: Range<usize>) -> Option<Named> {
    let own = &text[range.clone()];
    let name = own.trim();
    if name.is_empty() {
        return None;
    }
    let start = range.start + own.len() - own.trim_start().len();
    Some(Named {
        name: name.to_owned(),
        range: start..start + name.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_is_described() {
        let text = "% !TEX root = ../main.tex\n\\section*{Введение}\\label{in}\n\
                    \\input{part/one}\\cite[с.~3]{a, b}\\ref{in}\n% \\label{no}\n\
                    \\iffalse\\label{no}\\fi\\verb|\\label{no}|\\newcommand{\\x}[1]{\\ref{#1}}";
        let found = contents(text);
        assert_eq!(found.root.as_deref(), Some("../main.tex"));
        assert_eq!(found.sections[0].title, "Введение");
        assert!(!found.sections[0].is_numbered);
        let names =
            |list: &[Named]| -> Vec<String> { list.iter().map(|one| one.name.clone()).collect() };
        assert_eq!(names(&found.labels), ["in"]);
        assert_eq!(names(&found.references), ["in"]);
        assert_eq!(names(&found.citations), ["a", "b"]);
        assert_eq!(found.files[0].address, "part/one");
        assert_eq!(&text[found.files[0].range.clone()], "part/one");
        assert!(found.problems.is_empty(), "{:?}", found.problems);
    }

    #[test]
    fn main_file_needs_a_body() {
        let found = contents("\\documentclass{article}\n");
        assert!(found.has_class);
        assert_eq!(found.problems[0].kind, ProblemKind::NoDocument);
    }
}
