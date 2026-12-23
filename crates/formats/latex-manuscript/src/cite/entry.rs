//! Описание источника: порядок частей и знаки между ними. Результат — запись
//! LaTeX, потому что в полях бывают формулы и команды.

use ro_latex::bibliography::Entry;

use super::names::{Name, Names};

/// По каким правилам описаны источники.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Manner {
    /// Стили BibTeX `plain`, `unsrt` и похожие.
    #[default]
    Plain,
    /// То же с инициалами: `abbrv`, `ieeetr`.
    Short,
    /// Порядок и знаки ГОСТ Р 7.0.5.
    Gost,
}

/// Текст поля, в котором знаки таблиц и примечаний — просто знаки.
pub(super) fn clean(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut is_escaped = false;
    for symbol in text.chars() {
        if matches!(symbol, '%' | '&' | '#') && !is_escaped {
            output.push('\\');
        }
        is_escaped = symbol == '\\' && !is_escaped;
        output.push(if symbol.is_whitespace() { ' ' } else { symbol });
    }
    output.trim().to_owned()
}

fn field(entry: &Entry, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| entry.field(name)).map(clean)
}

pub(super) fn year(entry: &Entry) -> String {
    if let Some(year) = field(entry, &["year"]) {
        return year;
    }
    let date = field(entry, &["date"]).unwrap_or_default();
    date.split(['-', '/']).next().unwrap_or_default().to_owned()
}

pub(super) fn authors(entry: &Entry) -> Names {
    let known = ["author", "editor"]
        .iter()
        .find_map(|name| entry.field(name));
    Names::read(&clean(known.unwrap_or_default()))
}

/// Русский ли это источник: от языка зависят слова описания.
pub(super) fn is_russian(entry: &Entry) -> bool {
    let named = field(entry, &["langid", "language", "hyphenation"]);
    if let Some(named) = named {
        return named.to_lowercase().starts_with("ru");
    }
    let title = entry.field("title").unwrap_or_default();
    title
        .chars()
        .any(|own| ('\u{400}'..='\u{4FF}').contains(&own))
}

/// BibTeX печатает названия статей строчными буквами. Скобки это запрещают.
fn lowered(title: &str) -> String {
    let mut output = String::with_capacity(title.len());
    let mut depth = 0;
    let mut is_start = true;
    let mut is_command = false;
    for symbol in title.chars() {
        match symbol {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        let keeps = depth > 0 || is_start || is_command;
        is_command = symbol == '\\' || is_command && symbol.is_ascii_alphabetic();
        output.push(match keeps {
            true => symbol,
            false => symbol.to_ascii_lowercase(),
        });
        // После двоеточия начинается новое предложение.
        is_start = symbol == ':' || is_start && !symbol.is_alphanumeric();
    }
    output
}

fn pages(entry: &Entry) -> Option<String> {
    let own = field(entry, &["pages"])?;
    let own = own.replace("--", "–").replace('-', "–");
    Some(own.replace(" – ", "–"))
}

/// Описание целиком, без номера.
pub(super) fn describe(entry: &Entry, manner: Manner) -> String {
    match manner {
        Manner::Gost => gost(entry),
        _ => plain(entry, manner == Manner::Short),
    }
}

/// Предложения через точку.
struct Sentences(String);

impl Sentences {
    fn add(&mut self, own: impl AsRef<str>) {
        let own = own.as_ref().trim();
        if own.is_empty() {
            return;
        }
        if !self.0.is_empty() {
            self.0.push(' ');
        }
        self.0.push_str(own);
        let bare = own.trim_end_matches('}');
        if !bare.ends_with(['.', '?', '!']) {
            self.0.push('.');
        }
    }
}

fn joined(parts: impl IntoIterator<Item = Option<String>>, mark: &str) -> String {
    let parts = parts.into_iter().flatten().filter(|own| !own.is_empty());
    parts.collect::<Vec<_>>().join(mark)
}

fn list(names: &Names, show: impl Fn(&Name) -> String, is_russian: bool) -> String {
    let all: Vec<String> = names.all.iter().map(show).collect();
    if names.has_more || all.len() > 10 {
        let more = if is_russian { "и~др." } else { "et~al." };
        let first = if names.has_more { all.len() } else { 1 };
        return format!("{}, {more}", all[..first.min(all.len())].join(", "));
    }
    let and = if is_russian { "и" } else { "and" };
    match all.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} {and} {two}"),
        [first @ .., last] => {
            let comma = if is_russian { "" } else { "," };
            format!("{}{comma} {and} {last}", first.join(", "))
        }
    }
}

fn links(entry: &Entry) -> [Option<String>; 2] {
    let doi = entry.field("doi").map(|own| {
        let own = own.trim();
        let own = own.rsplit_once("doi.org/").map_or(own, |(_, own)| own);
        format!("DOI: \\url{{{own}}}")
    });
    let url = entry
        .field("url")
        .filter(|_| doi.is_none())
        .map(|own| format!("URL: \\url{{{}}}", own.trim()));
    [doi, url]
}

fn plain(entry: &Entry, is_short: bool) -> String {
    let is_russian = is_russian(entry);
    let word = |russian: &'static str, english: &'static str| {
        if is_russian { russian } else { english }
    };
    let show = |own: &Name| match is_short {
        true => {
            let parts = [Some(own.initials()), Some(own.family())];
            joined(parts, "~")
        }
        false => own.whole(),
    };
    let get = |names: &[&str]| field(entry, names);
    let mut output = Sentences(String::new());
    let editors = field(entry, &["editor"]).unwrap_or_default();
    let editors = Names::read(&editors);
    let has_author = entry.field("author").is_some();
    if has_author {
        output.add(list(&authors(entry), show, is_russian));
    } else if !editors.all.is_empty() {
        let word = match editors.all.len() {
            1 => word("ред.", "editor"),
            _ => word("ред.", "editors"),
        };
        output.add(format!("{}, {word}", list(&editors, show, is_russian)));
    } else if let Some(own) = get(&["organization", "institution", "key"]) {
        output.add(own);
    }
    let title = get(&["title"]).unwrap_or_default();
    let subtitle = get(&["subtitle"]).map(|own| format!(": {own}"));
    let title = format!("{title}{}", subtitle.unwrap_or_default());
    let date = joined(
        [get(&["month"]).map(|own| month(&own)), Some(year(entry))],
        " ",
    );
    let is_book = matches!(
        entry.kind.as_str(),
        "book"
            | "phdthesis"
            | "mastersthesis"
            | "thesis"
            | "proceedings"
            | "manual"
            | "collection"
            | "mvbook"
            | "booklet"
    );
    match (is_book, title.is_empty()) {
        (_, true) => {}
        (true, _) => output.add(format!("\\emph{{{title}}}")),
        (false, _) => output.add(lowered(&title)),
    }
    let number = |own: String| format!("{} {own}", word("номер", "number"));
    let volume = get(&["volume"]);
    let pages = pages(entry);
    let counted = pages.clone().map(|own| {
        let is_many = own.contains(['–', ',']);
        let word = match is_russian {
            true => "с.",
            false if is_many => "pages",
            false => "page",
        };
        format!("{word}~{own}")
    });
    match entry.kind.as_str() {
        "article" => {
            let journal = get(&["journal", "journaltitle"]);
            let journal = journal.map(|own| format!("\\emph{{{own}}}"));
            let issue = get(&["number", "issue"]).map(|own| format!("({own})"));
            let place = format!(
                "{}{}",
                volume.unwrap_or_default(),
                issue.unwrap_or_default()
            );
            let place = match (place.is_empty(), pages) {
                (true, _) => counted.unwrap_or_default(),
                (false, Some(pages)) => format!("{place}:{pages}"),
                (false, None) => place,
            };
            output.add(joined([journal, Some(place), Some(date)], ", "));
        }
        "inproceedings" | "incollection" | "conference" | "inbook" => {
            let editors = (has_author && !editors.all.is_empty()).then(|| {
                let word = word(
                    "ред.",
                    if editors.all.len() > 1 {
                        "editors"
                    } else {
                        "editor"
                    },
                );
                format!("{}, {word}", list(&editors, show, is_russian))
            });
            let book = get(&["booktitle"]).map(|own| format!("\\emph{{{own}}}"));
            let volume = volume.map(|own| format!("{} {own}", word("том", "volume")));
            let address = get(&["address", "location", "venue"]);
            let own = joined([editors, book, volume, counted, address, Some(date)], ", ");
            output.add(format!("{} {own}", word("В:", "In")));
            output.add(get(&["publisher", "organization"]).unwrap_or_default());
        }
        "phdthesis" | "mastersthesis" | "thesis" => {
            let kind = get(&["type"]).filter(|own| !own.contains("thesis"));
            let kind = kind.unwrap_or_else(|| {
                let own = match entry.kind.as_str() {
                    "mastersthesis" => word("Магистерская диссертация", "Master's thesis"),
                    _ => word("Диссертация", "PhD thesis"),
                };
                own.to_owned()
            });
            let school = get(&["school", "institution"]);
            let address = get(&["address", "location"]);
            output.add(joined([Some(kind), school, address, Some(date)], ", "));
        }
        "techreport" | "report" => {
            let kind = get(&["type"]);
            let kind = kind.unwrap_or_else(|| word("Отчёт", "Technical report").to_owned());
            let kind = joined([Some(kind), get(&["number"])], " ");
            let place = get(&["institution"]);
            let address = get(&["address", "location"]);
            output.add(joined([Some(kind), place, address, Some(date)], ", "));
        }
        _ => {
            let volume = volume.map(|own| format!("{} {own}", word("Том", "Volume")));
            let series = get(&["series"]);
            output.add(joined([volume, get(&["number"]).map(number), series], ", "));
            let edition = get(&["edition"]).map(|own| {
                let is_number = own.chars().all(|one| one.is_ascii_digit());
                let own = if is_number && !is_russian {
                    ordinal(&own)
                } else {
                    own
                };
                format!("{own} {}", word("изд.", "edition"))
            });
            let made = get(&["publisher", "howpublished", "organization"]);
            let address = get(&["address", "location"]);
            output.add(joined([made, address, edition, Some(date)], ", "));
        }
    }
    output.add(get(&["note"]).unwrap_or_default());
    for link in links(entry).into_iter().flatten() {
        output.add(link);
    }
    output.0
}

fn ordinal(own: &str) -> String {
    let ending = match own {
        "11" | "12" | "13" => "th",
        own if own.ends_with('1') => "st",
        own if own.ends_with('2') => "nd",
        own if own.ends_with('3') => "rd",
        _ => "th",
    };
    format!("{own}{ending}")
}

/// Сокращения `jan`, `feb` BibTeX раскрывает сам.
fn month(own: &str) -> String {
    const MONTHS: [(&str, &str); 12] = [
        ("jan", "January"),
        ("feb", "February"),
        ("mar", "March"),
        ("apr", "April"),
        ("may", "May"),
        ("jun", "June"),
        ("jul", "July"),
        ("aug", "August"),
        ("sep", "September"),
        ("oct", "October"),
        ("nov", "November"),
        ("dec", "December"),
    ];
    let number = own.parse::<usize>().ok().and_then(|own| own.checked_sub(1));
    let by_number = number.and_then(|own| MONTHS.get(own));
    let mut known = MONTHS.iter();
    let found = by_number.or_else(|| known.find(|(short, _)| *short == own.to_lowercase()));
    found.map_or(own.to_owned(), |(_, whole)| (*whole).to_owned())
}

fn gost(entry: &Entry) -> String {
    let is_russian = is_russian(entry);
    let word = |russian: &'static str, english: &'static str| {
        if is_russian { russian } else { english }
    };
    let get = |names: &[&str]| field(entry, names);
    let names = authors(entry);
    let has_author = entry.field("author").is_some();
    let show = |own: &Name| joined([Some(own.family()), Some(own.initials())], "~");
    let mut output = String::new();
    // Больше трёх авторов в начале описания не называют.
    if has_author && !names.all.is_empty() {
        let is_many = names.all.len() > 3 || names.has_more;
        let count = if is_many { 1 } else { names.all.len() };
        let shown: Vec<String> = names.all[..count].iter().map(show).collect();
        output.push_str(&shown.join(", "));
        if is_many {
            output.push_str(word(" [и~др.]", " [et~al.]"));
        }
        if !output.ends_with('.') {
            output.push('.');
        }
        output.push(' ');
    }
    output.push_str(&get(&["title"]).unwrap_or_default());
    if let Some(own) = get(&["subtitle"]) {
        output.push_str(&format!(" : {own}"));
    }
    let thesis = match entry.kind.as_str() {
        "phdthesis" | "thesis" => Some(word("дис.", "PhD thesis")),
        "mastersthesis" => Some(word("магистерская дис.", "Master's thesis")),
        _ => None,
    };
    if let Some(own) = get(&["type"]).or(thesis.map(str::to_owned)) {
        output.push_str(&format!(" : {own}"));
    }
    if !has_author && !names.all.is_empty() {
        let shown: Vec<String> = names
            .all
            .iter()
            .map(|own| joined([Some(own.initials()), Some(own.family())], "~"))
            .collect();
        let word = word("под ред.", "ed. by");
        output.push_str(&format!(" / {word} {}", shown.join(", ")));
    }
    let mut parts = Vec::new();
    let host = get(&["journal", "journaltitle", "booktitle"]);
    if let Some(host) = &host {
        output.push_str(&format!(" // {host}"));
    }
    if let Some(own) = get(&["edition"]) {
        parts.push(format!("{own} {}", word("изд.", "ed.")));
    }
    let address = get(&["address", "location"]);
    let made = get(&[
        "publisher",
        "school",
        "institution",
        "organization",
        "howpublished",
    ]);
    let made = joined([address, made], " : ");
    parts.push(joined([Some(made), Some(year(entry))], ", "));
    let volume = get(&["volume"]).map(|own| format!("{}~{own}", word("Т.", "Vol.")));
    let number = get(&["number", "issue"]).map(|own| format!("{}~{own}", word("№", "No.")));
    parts.push(joined([volume, number], ", "));
    if let Some(own) = pages(entry) {
        parts.push(format!("{}~{own}", word("С.", "P.")));
    }
    if let Some(own) = get(&["pagetotal", "numpages"]) {
        parts.push(format!("{own}~{}", word("с.", "p.")));
    }
    if let Some(own) = get(&["note"]) {
        parts.push(own);
    }
    let [doi, url] = links(entry);
    let seen = get(&["urldate"]).map(|own| {
        let mut date: Vec<&str> = own.split('-').collect();
        date.reverse();
        format!(
            " ({}: {})",
            word("дата обращения", "visited on"),
            date.join(".")
        )
    });
    parts.extend(doi);
    parts.extend(url.map(|own| own + &seen.unwrap_or_default()));
    for part in parts.iter().filter(|own| !own.is_empty()) {
        if !output.trim_end_matches('}').ends_with('.') {
            output.push('.');
        }
        output.push_str(&format!(" — {part}"));
    }
    if !output.trim_end_matches('}').ends_with('.') {
        output.push('.');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> Entry {
        ro_latex::bibliography::read(text).entries.remove(0)
    }

    #[test]
    fn article_follows_plain() {
        let own = entry(
            "@article{a, author={Knuth, Donald E. and Leslie Lamport}, \
             title={The {TeX} Way: Part One}, journal={J. Math}, volume=5, number=2, \
             pages={10--20}, year=1990}",
        );
        assert_eq!(
            describe(&own, Manner::Plain),
            "Donald E. Knuth and Leslie Lamport. The {TeX} way: Part one. \
             \\emph{J. Math}, 5(2):10–20, 1990."
        );
        assert!(describe(&own, Manner::Short).starts_with("D.~E.~Knuth and L.~Lamport."));
    }

    #[test]
    fn russian_entry_follows_gost() {
        let own = entry(
            "@article{a, author={Иванов, Иван Петрович and Петров, П.}, title={О числах}, \
             journal={Вестник}, volume=5, number=2, pages={10-20}, year=2020}",
        );
        assert_eq!(
            describe(&own, Manner::Gost),
            "Иванов~И.~П., Петров~П. О числах // Вестник. — 2020. — Т.~5, №~2. — С.~10–20."
        );
    }

    #[test]
    fn field_signs_stay_signs() {
        assert_eq!(clean("50% of A \\& B & C"), "50\\% of A \\& B \\& C");
    }
}
