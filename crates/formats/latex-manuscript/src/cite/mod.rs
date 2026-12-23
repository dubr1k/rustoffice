//! Список литературы и ссылки на источники: BibTeX, `natbib` и `biblatex`.

mod entry;
mod names;
mod order;

use std::collections::HashMap;

use ro_latex::bibliography::Entry;
use ro_manuscript::{Piece, TextLook};

pub(crate) use entry::Manner;
pub(crate) use order::Sorting;

use crate::NoticeKind;
use crate::engine::Engine;
use crate::files::BUILT_IN;
use crate::flow::Item;
use crate::measure::twips;
use crate::token::{Kind, Token, source, trim};

/// Источников в одном документе.
const MAX_ENTRIES: usize = 20_000;

/// Как выглядит ссылка на источник.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Look {
    /// `[1]`
    #[default]
    Number,
    /// `[Кну84]`
    Label,
    /// `Кнут (1984)`
    Year,
}

/// То, что ссылка печатает об источнике.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Mark {
    pub label: String,
    pub authors: String,
    pub year: String,
    pub title: String,
}

/// Известное прошлой сборке: ссылки стоят раньше списка.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Sources {
    pub marks: HashMap<String, Mark>,
    pub style: Style,
}

/// Правила списка и ссылок.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Style {
    pub look: Look,
    pub manner: Manner,
    pub sorting: Sorting,
    /// Скобки круглые, а не квадратные.
    pub is_round: bool,
    /// Номер стоит над строкой.
    pub is_raised: bool,
    /// Соседние номера сливаются: `[1–3]`.
    pub is_compact: bool,
    /// Команды `biblatex`: `\cite` там без скобок.
    pub is_biblatex: bool,
}

#[derive(Default)]
pub(crate) struct Cites {
    pub style: Style,
    /// Файлы из `\addbibresource`.
    resources: Vec<String>,
    /// Ключи по порядку первых ссылок.
    cited: Vec<String>,
    takes_all: bool,
    /// Стиль уже выбран явно.
    is_chosen: bool,
}

impl Engine<'_> {
    pub(crate) fn cite_command(&mut self, name: &str) -> bool {
        let base = name.trim_end_matches('s');
        match name {
            "cite" | "citep" | "citet" | "citealt" | "citealp" | "citeauthor" | "citeyear"
            | "citeyearpar" | "citetitle" | "citenum" | "parencite" | "textcite" | "autocite"
            | "footcite" | "footcitetext" | "fullcite" | "footfullcite" | "smartcite"
            | "supercite" | "Cite" | "Citep" | "Citet" | "Citeauthor" | "Parencite"
            | "Textcite" | "Autocite" | "citefullauthor" | "citedate" | "citeurl"
            | "onlinecite" => self.cite(name),
            "cites" | "parencites" | "textcites" | "autocites" | "footcites" => {
                // Несколько ссылок подряд: каждая со своими уточнениями.
                self.cite(base);
                while self
                    .mouth
                    .peek()
                    .is_some_and(|own| matches!(own.kind, Kind::Open | Kind::Char('[')))
                {
                    self.write(" ");
                    self.cite(base);
                }
            }
            "nocite" => {
                let keys = self.name();
                self.remember_keys(&keys);
            }
            "bibliographystyle" => {
                let own = self.name();
                self.choose_style(&own);
            }
            "bibliography" => {
                let own = self.name();
                let files: Vec<String> = own.split(',').map(|own| own.trim().to_owned()).collect();
                if self.in_body {
                    self.print_sources(&files, None, true);
                } else {
                    self.cites.resources.extend(files);
                }
            }
            "addbibresource" | "addglobalbib" | "addsectionbib" => {
                self.optional();
                let own = self.name();
                self.cites.resources.push(own);
            }
            "printbibliography" => {
                let options = self.optional().unwrap_or_default();
                let mut title = None;
                let mut has_title = true;
                for (key, value) in self.settings(&options) {
                    match key.as_str() {
                        "title" => title = value,
                        "heading" => has_title = value.is_none_or(|own| source(&own) != "none"),
                        _ => {}
                    }
                }
                let files = self.cites.resources.clone();
                self.print_sources(&files, title, has_title);
            }
            "bibitem" => self.source_item(),
            "newblock" => self.write(" "),
            "bibinfo" | "bibfield" => {
                self.required();
                let text = self.required();
                self.mouth.push(text);
            }
            "bibnamedelima" | "bibnamedelimb" | "bibinitperiod" => {}
            _ => return false,
        }
        true
    }

    /// Настройки пакетов `natbib` и `biblatex`.
    pub(crate) fn cite_package(&mut self, name: &str, options: &[Token]) {
        let settings = self.settings(options);
        let style = &mut self.cites.style;
        match name {
            "natbib" => {
                // Без настроек `natbib` ссылается на автора и год.
                style.look = Look::Year;
                style.is_round = true;
                for (key, _) in &settings {
                    match key.as_str() {
                        "numbers" => (style.look, style.is_round) = (Look::Number, false),
                        "super" => {
                            (style.look, style.is_raised) = (Look::Number, true);
                        }
                        "authoryear" => style.look = Look::Year,
                        "square" => style.is_round = false,
                        "round" => style.is_round = true,
                        "sort&compress" | "compress" => style.is_compact = true,
                        _ => {}
                    }
                }
                self.cites.is_chosen = style.look == Look::Number;
            }
            "biblatex" => {
                style.is_biblatex = true;
                style.sorting = Sorting::Names;
                let mut sorting = None;
                for (key, value) in settings {
                    let value = source(&value.unwrap_or_default());
                    match key.as_str() {
                        "style" | "citestyle" | "bibstyle" => {
                            let own = &mut self.cites.style;
                            if value.contains("authoryear") || value.contains("apa") {
                                (own.look, own.is_round) = (Look::Year, true);
                            } else if value.starts_with("alpha") {
                                own.look = Look::Label;
                            }
                            if value.contains("gost") {
                                own.manner = Manner::Gost;
                            } else if value.contains("ieee") || value.contains("phys") {
                                own.manner = Manner::Short;
                                own.sorting = Sorting::Cited;
                            }
                            own.is_compact |= value.contains("comp");
                        }
                        "sorting" => {
                            sorting = Some(match value.as_str() {
                                "none" => Sorting::Cited,
                                _ => Sorting::Names,
                            });
                        }
                        "giveninits" | "firstinits" if value != "false" => {
                            let own = &mut self.cites.style.manner;
                            if *own == Manner::Plain {
                                *own = Manner::Short;
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(sorting) = sorting {
                    self.cites.style.sorting = sorting;
                }
                self.cites.is_chosen = true;
            }
            "cite" => style.is_compact = true,
            _ => {}
        }
    }

    fn choose_style(&mut self, name: &str) {
        let name = name.rsplit('/').next().unwrap_or_default().to_lowercase();
        let style = &mut self.cites.style;
        let is_gost = name.contains("gost") || name.starts_with("ugost");
        style.sorting = match name.as_str() {
            "unsrt" | "unsrtnat" | "ieeetr" | "ieeetran" | "apsrev" | "naturemag" => Sorting::Cited,
            name if is_gost && !name.ends_with('s') => Sorting::Cited,
            _ => Sorting::Names,
        };
        style.manner = match name.as_str() {
            _ if is_gost => Manner::Gost,
            "abbrv" | "abbrvnat" | "ieeetr" | "ieeetran" | "acm" | "siam" | "apalike"
            | "apsrev" | "naturemag" | "splncs04" => Manner::Short,
            _ => Manner::Plain,
        };
        if !self.cites.is_chosen {
            style.look = match name.as_str() {
                "alpha" | "amsalpha" => Look::Label,
                "apalike" | "plainnat" | "abbrvnat" | "unsrtnat" | "chicago" | "agsm" => Look::Year,
                _ if style.is_round => Look::Year,
                _ => Look::Number,
            };
        }
        self.labels.found.sources.style = self.cites.style;
    }

    fn remember_keys(&mut self, keys: &str) {
        for key in keys.split(',').map(str::trim).filter(|own| !own.is_empty()) {
            if key == "*" {
                self.cites.takes_all = true;
            } else if !self.cites.cited.iter().any(|own| own == key) {
                self.cites.cited.push(key.to_owned());
            }
        }
    }

    /// Ссылка вместе с уточнениями: `\cite[см.][с.~5]{a,b}`.
    fn cite(&mut self, name: &str) {
        self.star();
        let first = self.optional();
        let second = self.optional();
        let (before, after) = match (first, second) {
            (first, None) => (None, first),
            (first, second) => (first, second),
        };
        let keys = self.name();
        self.remember_keys(&keys);
        if !self.in_body {
            return;
        }
        // Стиль бывает назван в конце документа, вместе со списком.
        let mut style = self.cites.style;
        if !self.cites.is_chosen && self.labels.known_style().look != Look::default() {
            style = self.labels.known_style();
        }
        let is_note = matches!(name, "footcite" | "footcitetext" | "footfullcite");
        if is_note {
            let mut tokens = vec![Token::command("fullcite", self.place)];
            tokens.push(Token::new(Kind::Open, self.place));
            tokens.extend(crate::token::plain(&keys, self.place));
            tokens.push(Token::new(Kind::Close, self.place));
            return self.footnote(tokens);
        }
        let mut marks = Vec::new();
        for key in keys.split(',').map(str::trim).filter(|own| !own.is_empty()) {
            match self.labels.source(key) {
                Some(mark) => marks.push((key.to_owned(), mark)),
                None => {
                    self.notice(NoticeKind::Source(key.to_owned()));
                    let mark = Mark {
                        label: "?".to_owned(),
                        authors: key.to_owned(),
                        year: "?".to_owned(),
                        title: key.to_owned(),
                    };
                    marks.push((key.to_owned(), mark));
                }
            }
        }
        if marks.is_empty() {
            return;
        }
        let pieces = |engine: &mut Self, own: Option<Vec<Token>>| match own {
            Some(own) if !trim(&own).is_empty() => engine.inline(own),
            _ => Vec::new(),
        };
        let before = pieces(self, before);
        let after = pieces(self, after);
        self.show_cite(name, style, &marks, before, after);
    }

    fn show_cite(
        &mut self,
        name: &str,
        style: Style,
        marks: &[(String, Mark)],
        before: Vec<Piece>,
        after: Vec<Piece>,
    ) {
        let name = name.to_lowercase();
        let is_year = style.look == Look::Year;
        // Что печатается: часть описания или сама ссылка.
        let part: Option<fn(&Mark) -> String> = match name.as_str() {
            "citeauthor" | "citefullauthor" => Some(|own| own.authors.clone()),
            "citeyear" | "citedate" | "citeyearpar" => Some(|own| own.year.clone()),
            "citetitle" | "citeurl" => Some(|own| own.title.clone()),
            "fullcite" => Some(|own| format!("{}. {}, {}", own.authors, own.title, own.year)),
            _ => None,
        };
        if let Some(part) = part {
            let is_bracketed = name == "citeyearpar";
            self.write(if is_bracketed { "(" } else { "" });
            for (index, (key, mark)) in marks.iter().enumerate() {
                self.write(if index > 0 { ", " } else { "" });
                self.cite_link(key, &part(mark));
            }
            self.cite_tail(after);
            self.write(if is_bracketed { ")" } else { "" });
            return;
        }
        // Автор стоит в тексте, а в скобках — год или номер.
        let is_text = matches!(name.as_str(), "citet" | "textcite" | "citealt")
            || is_year && name == "cite" && !style.is_biblatex;
        let is_bare = matches!(
            name.as_str(),
            "citealt" | "citealp" | "citenum" | "onlinecite"
        ) || is_year && name == "cite" && style.is_biblatex;
        let (open, close) = match (is_bare, style.is_round || is_year) {
            (true, _) => ("", ""),
            (_, true) => ("(", ")"),
            _ => ("[", "]"),
        };
        if is_text {
            for (index, (key, mark)) in marks.iter().enumerate() {
                self.write(if index > 0 { ", " } else { "" });
                self.write(&format!("{}\u{A0}{open}", mark.authors));
                if index == 0 {
                    self.cite_head(&before);
                }
                self.cite_link(key, if is_year { &mark.year } else { &mark.label });
                if index + 1 == marks.len() {
                    self.cite_tail(after.clone());
                }
                self.write(close);
            }
            return;
        }
        let is_raised = style.is_raised || name == "supercite";
        let look = self.scope.look.clone();
        if is_raised {
            self.flow.unspace();
            self.scope.look.script = Some(ro_manuscript::Script::Above);
        }
        self.write(if is_raised { "" } else { open });
        self.cite_head(&before);
        if is_year {
            for (index, (key, mark)) in marks.iter().enumerate() {
                self.write(if index > 0 { "; " } else { "" });
                let comma = if style.is_biblatex { "" } else { "," };
                let text = format!("{}{comma} {}", mark.authors, mark.year);
                self.cite_link(key, &text);
            }
        } else {
            self.cite_numbers(marks, style.is_compact);
        }
        self.cite_tail(after);
        self.write(if is_raised { "" } else { close });
        self.scope.look = look;
    }

    /// Номера по порядку. Три соседних и больше сливаются в промежуток.
    fn cite_numbers(&mut self, marks: &[(String, Mark)], is_compact: bool) {
        let mut marks: Vec<_> = marks.iter().collect();
        let number = |own: &(String, Mark)| own.1.label.parse::<i64>().ok();
        if is_compact {
            marks.sort_by_key(|own| number(own));
        }
        let mut index = 0;
        while index < marks.len() {
            self.write(if index > 0 { ", " } else { "" });
            let mut end = index;
            while is_compact
                && end + 1 < marks.len()
                && let (Some(this), Some(next)) = (number(marks[end]), number(marks[end + 1]))
                && next == this + 1
            {
                end += 1;
            }
            let (key, mark) = marks[index];
            self.cite_link(key, &mark.label);
            if end >= index + 2 {
                self.write("–");
                let (key, mark) = marks[end];
                self.cite_link(key, &mark.label);
                index = end;
            }
            index += 1;
        }
    }

    fn cite_head(&mut self, before: &[Piece]) {
        for piece in before {
            self.piece(piece.clone());
        }
        if !before.is_empty() {
            self.write(" ");
        }
    }

    fn cite_tail(&mut self, after: Vec<Piece>) {
        if !after.is_empty() {
            self.write(", ");
        }
        for piece in after {
            self.piece(piece);
        }
    }

    fn cite_link(&mut self, key: &str, text: &str) {
        let target = format!("#{}", self.labels.bookmark(&bookmark(key)));
        let text = vec![Piece::Text(text.to_owned(), self.scope.look.clone())];
        self.piece(Piece::Link(target, text));
    }

    // Список.

    pub(crate) fn begin_cites(&mut self, name: &str) -> bool {
        if name != "thebibliography" {
            return false;
        }
        let widest = self.required();
        if self.in_body {
            let count = self.flat(&widest).chars().count().clamp(1, 12);
            self.start_sources(None, true, count);
        }
        true
    }

    pub(crate) fn end_cites(&mut self, name: &str) -> bool {
        if name != "thebibliography" {
            return false;
        }
        self.end_paragraph();
        true
    }

    /// Заголовок списка и отступ его пунктов.
    fn start_sources(&mut self, title: Option<Vec<Token>>, has_title: bool, widest: usize) {
        self.settle_item();
        self.end_paragraph();
        if has_title {
            let title = match title {
                Some(title) => title,
                None => {
                    let word = match self.page.has_chapters {
                        true => "bibname",
                        false => "refname",
                    };
                    vec![Token::command(word, self.place)]
                }
            };
            let pieces = self.inline(title);
            self.flow.has_page_break |= self.page.has_chapters;
            self.styled("Unnumbered1", pieces);
        }
        let hang = twips(self.em() * (0.55 * widest as f64 + 1.3));
        self.scope.start += hang;
        self.scope.first = Some(0);
        self.need_counter("bibitem");
        self.set("bibitem", 0);
    }

    fn source_item(&mut self) {
        let label = self.optional().map(|own| self.flat(&own));
        let key = self.name();
        if !self.in_body {
            return;
        }
        let mut mark = Mark::default();
        match label.as_deref() {
            // Запись `natbib`: `Кнут(1984)Кнут, Дональд`.
            Some(label) if label.contains('(') => {
                let (authors, rest) = label.split_once('(').unwrap_or((label, ""));
                let year = rest.split(')').next().unwrap_or_default();
                mark.authors = authors.trim().to_owned();
                mark.year = year.to_owned();
            }
            Some(label) => label.clone_into(&mut mark.label),
            None => {}
        }
        if mark.label.is_empty() {
            self.step("bibitem");
            mark.label = self.value("bibitem").to_string();
        }
        if mark.authors.is_empty() {
            mark.authors.clone_from(&key);
        }
        let look = match mark.year.is_empty() {
            true => Look::Number,
            false => self.cites.style.look,
        };
        self.list_source(&key, mark, look);
    }

    /// Начинает пункт списка.
    fn list_source(&mut self, key: &str, mark: Mark, look: Look) {
        self.settle_item();
        self.end_paragraph();
        self.flow.before = self.flow.before.max(twips(3.0));
        let hang = self.scope.start;
        let shown = (look != Look::Year).then(|| format!("[{}]", mark.label));
        self.scope.mark = Some((mark.label.clone(), "bibitem".into()));
        self.labels.found.sources.marks.insert(key.to_owned(), mark);
        let name = self.labels.bookmark(&bookmark(key));
        self.flow
            .marks
            .extend([Piece::BookmarkStart(name.clone()), Piece::BookmarkEnd(name)]);
        match shown {
            Some(shown) => {
                self.flow.item = Some(Item {
                    list: None,
                    label: vec![Piece::Text(shown, TextLook::default())],
                    hang,
                });
            }
            None => self.scope.first = Some(-hang),
        }
    }

    fn print_sources(&mut self, files: &[String], title: Option<Vec<Token>>, has_title: bool) {
        if !self.in_body {
            return;
        }
        let entries = self.read_sources(files);
        if entries.is_empty() {
            // Готовый список, который BibTeX записал рядом с документом.
            let list = self.files.first().map(|own| {
                let stem = own.rsplit_once('.').map_or(own.as_str(), |(stem, _)| stem);
                format!("{stem}.bbl")
            });
            if let Some(list) = list
                && !self.cites.style.is_biblatex
                && let Ok(text) = self.supply.read(&list)
            {
                let file = self.file(&list);
                self.mouth.open(file, text.into(), true);
                return;
            }
        }
        for key in self.cites.cited.clone() {
            if !entries.contains_key(&key) {
                self.notice(NoticeKind::Source(key));
            }
        }
        let style = self.cites.style;
        let chosen = order::chosen(entries, &self.cites.cited, self.cites.takes_all, style);
        if chosen.is_empty() {
            return;
        }
        let widest = chosen.iter().map(|(_, own)| own.label.chars().count());
        let widest = widest.max().unwrap_or(1) + 2;
        self.open("");
        self.start_sources(
            title,
            has_title,
            if style.look == Look::Year { 2 } else { widest },
        );
        for (own, mut mark) in chosen {
            let text = entry::describe(&own, style.manner);
            mark.authors = self.plain_source(&mark.authors);
            mark.title = self.plain_source(&mark.title);
            mark.label = self.plain_source(&mark.label);
            self.open("");
            self.list_source(&own.key, mark, style.look);
            self.typeset_source(&text);
            self.end_paragraph();
            self.close();
        }
        self.close();
    }

    /// Собирает запись LaTeX, которую составил сам сборщик.
    fn typeset_source(&mut self, text: &str) {
        self.mouth.back(Token::new(Kind::Stop, self.place));
        self.styles.insert(BUILT_IN);
        self.mouth.open(BUILT_IN, text.into(), false);
        let level = self.level();
        self.run();
        self.close_to(level);
    }

    /// Часть описания обычным текстом: её печатают ссылки.
    fn plain_source(&mut self, text: &str) -> String {
        let outer = std::mem::replace(&mut self.flow, crate::flow::Flow::inline());
        self.typeset_source(text);
        let own = std::mem::replace(&mut self.flow, outer);
        let paragraph = ro_manuscript::Paragraph {
            pieces: own.into_pieces(),
            ..Default::default()
        };
        paragraph.text()
    }

    fn read_sources(&mut self, files: &[String]) -> HashMap<String, Entry> {
        let mut output = HashMap::new();
        for file in files.iter().filter(|own| !own.is_empty()) {
            let name = match file.ends_with(".bib") {
                true => file.clone(),
                false => format!("{file}.bib"),
            };
            let Ok(text) = self.supply.read(&name) else {
                self.notice(NoticeKind::File(name));
                continue;
            };
            self.file(&name);
            for entry in ro_latex::bibliography::read(&text).entries {
                if output.len() >= MAX_ENTRIES {
                    break;
                }
                output.entry(entry.key.clone()).or_insert(entry);
            }
        }
        inherit(&mut output);
        output
    }
}

/// Имя закладки источника. Метки документа с ним не совпадут.
fn bookmark(key: &str) -> String {
    format!("cite:{key}")
}

/// Статья сборника берёт недостающее у записи из поля `crossref`.
fn inherit(entries: &mut HashMap<String, Entry>) {
    let links: Vec<(String, String)> = entries
        .values()
        .filter_map(|own| Some((own.key.clone(), own.field("crossref")?.trim().to_owned())))
        .collect();
    for (key, parent) in links {
        let Some(parent) = entries.get(&parent).cloned() else {
            continue;
        };
        let Some(own) = entries.get_mut(&key) else {
            continue;
        };
        for (name, value) in parent.fields {
            let name = if name == "title" { "booktitle" } else { &name };
            let is_personal = matches!(name, "author" | "crossref" | "pages" | "key");
            if !is_personal && own.field(name).is_none() {
                own.fields.push((name.to_owned(), value));
            }
        }
    }
}
