//! Документ одной страницей без сценариев и внешних файлов.

use ro_codecs::base64;
use ro_codecs::xml::{escape_attribute, escape_text};
use ro_i18n::{Language, Phrase};
use ro_manuscript::{
    Block, Break, Level, Manuscript, Marker, NoteKind, Paragraph, Picture, Piece, RevisionKind,
    StyleKind, TextLook,
};

use super::{PageError, sheet};
use crate::read;

/// Даже если разметку подменят, браузер ничего не запросит и не запустит.
const POLICY: &str = "default-src 'none'; img-src data:; style-src 'unsafe-inline'";
const STYLE: &str = "body{max-width:46rem;margin:2rem auto;padding:0 1rem;overflow-wrap:break-word}\n\
     p,h1,h2,h3,h4,h5,h6,li{white-space:pre-wrap}\n\
     table{border-collapse:collapse}\n\
     td,th{padding:2pt 5.4pt;vertical-align:top;text-align:left;font-weight:normal}\n\
     img{max-width:100%}\n\
     .notes{margin-top:3em;border-top:1px solid #8886}\n";

pub(super) struct Writer<'a> {
    manuscript: &'a Manuscript,
    output: String,
    /// Открытые списки: номер списка, метка и открыт ли пункт.
    open: Vec<(usize, &'static str)>,
    /// Следующие номера пунктов по спискам и уровням.
    numbers: Vec<Vec<u32>>,
    /// Сноски в порядке упоминания.
    cited: Vec<usize>,
    /// Тексты абзацев для проверки готовой страницы.
    texts: Vec<String>,
    notices: Vec<Phrase>,
}

/// Готовит страницу, читает её обратно и сверяет текст.
pub fn page(
    manuscript: &Manuscript,
    title: &str,
    language: Language,
) -> Result<(String, Vec<Phrase>), PageError> {
    let levels = manuscript.lists.iter().map(|list| {
        let starts = list.levels.iter().map(|level| level.start);
        starts.collect()
    });
    let mut writer = Writer {
        manuscript,
        output: String::new(),
        open: Vec::new(),
        numbers: levels.collect(),
        cited: Vec::new(),
        texts: Vec::new(),
        notices: Vec::new(),
    };
    writer.blocks(&manuscript.blocks);
    writer.footnotes(language);
    if !manuscript.comments.is_empty() {
        writer.notice(Phrase::new(
            "Примечания рецензентов на страницу не попали",
            "Reviewer comments were left out of the page",
        ));
    }
    let own = manuscript.properties.get(ro_properties::Property::Title);
    let title = if own.trim().is_empty() { title } else { own };
    let (title, tag, body) = (escape_text(title.trim()), language.tag(), &writer.output);
    let styles = styles(manuscript);
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"{tag}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<style>\n{STYLE}{styles}</style>\n</head>\n<body>\n{body}</body>\n</html>\n"
    );
    match check(&html, &writer.texts) {
        true => Ok((html, writer.notices)),
        false => Err(PageError::Unverified),
    }
}

/// Сверяет непустые абзацы страницы с записанными.
fn check(html: &str, expected: &[String]) -> bool {
    let mut found = Vec::new();
    for block in read::read(html).blocks {
        match block {
            ro_excerpt::Block::Paragraph(paragraph) => found.push(paragraph.text()),
            ro_excerpt::Block::Table(table) => {
                let cells = table.rows.iter().flatten();
                let paragraphs = cells.flat_map(|cell| &cell.paragraphs);
                found.extend(paragraphs.map(ro_excerpt::Paragraph::text));
            }
        }
    }
    // Вложенные таблицы читаются строками с табуляцией, поэтому сверяются
    // только видимые знаки.
    let visible = |texts: &[String]| {
        let symbols = texts.iter().flat_map(|text| text.chars());
        symbols.filter(|c| !c.is_whitespace()).collect::<String>()
    };
    visible(&found) == visible(expected)
}

/// Класс стиля абзаца.
fn class(manuscript: &Manuscript, paragraph: &Paragraph) -> Option<String> {
    let id = paragraph.style.as_deref()?;
    let place = manuscript.styles.iter().position(|style| style.id == id)?;
    Some(format!("s{place}"))
}

fn styles(manuscript: &Manuscript) -> String {
    let plain = Paragraph::default();
    let base = manuscript.text_look(&plain, &TextLook::default());
    let mut css = format!("body{{{}}}\n", sheet::text(&base, &TextLook::default()));
    let look = manuscript.paragraph_look(&plain);
    css += &format!("p,li{{{}}}\n", sheet::paragraph(&look));
    for (place, style) in manuscript.styles.iter().enumerate() {
        if style.kind != StyleKind::Paragraph {
            continue;
        }
        let paragraph = Paragraph {
            style: Some(style.id.clone()),
            ..Paragraph::default()
        };
        // У заголовков браузера есть свой вид, поэтому жирность и кегль
        // задаются явно.
        let look = manuscript.text_look(&paragraph, &TextLook::default());
        let mut text = sheet::text(&look, &TextLook::default());
        if look.bold != Some(true) {
            text += "font-weight:normal;";
        }
        let look = manuscript.paragraph_look(&paragraph);
        css += &format!(".s{place}{{{text}{}}}\n", sheet::paragraph(&look));
    }
    css
}

/// Адреса, которые можно открыть из страницы.
fn address(target: &str) -> Option<String> {
    if let Some(place) = target.strip_prefix('#') {
        return Some(format!("#{}", anchor(place)));
    }
    let lower = target.trim().to_ascii_lowercase();
    let known = ["http://", "https://", "mailto:", "tel:", "ftp://"];
    let is_known = known.iter().any(|start| lower.starts_with(start));
    is_known.then(|| target.trim().to_owned())
}

fn anchor(name: &str) -> String {
    name.replace(char::is_whitespace, "_")
}

impl Writer<'_> {
    pub(super) fn raw(&mut self, text: &str) {
        self.output.push_str(text);
    }

    fn notice(&mut self, notice: Phrase) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }

    pub(super) fn blocks(&mut self, blocks: &[Block]) {
        let outer = std::mem::take(&mut self.open);
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) => self.paragraph(paragraph),
                Block::Table(table) => {
                    self.close_lists(0);
                    self.table(table);
                }
            }
        }
        self.close_lists(0);
        self.open = outer;
    }

    fn close_lists(&mut self, depth: usize) {
        while self.open.len() > depth {
            if let Some((_, tag)) = self.open.pop() {
                self.raw(&format!("</li></{tag}>"));
            }
        }
    }

    fn paragraph(&mut self, paragraph: &Paragraph) {
        let look = self.manuscript.paragraph_look(paragraph);
        let item = look.list.and_then(|(list, level)| {
            let level = usize::from(level);
            let known = self.manuscript.lists.get(list)?.levels.get(level)?;
            Some((list, level, known))
        });
        let heading = self.manuscript.heading(paragraph).map(|level| level.min(6));
        let start = self.texts.len();
        self.texts.push(String::new());
        match item {
            Some((list, level, known)) if heading.is_none() => {
                self.item(list, level, known);
                // Отступы пунктов задаёт сам список.
                self.open_tag("span", paragraph, "");
                self.line(paragraph, start);
                self.raw("</span>");
            }
            _ => {
                self.close_lists(0);
                let tag = heading.map_or_else(|| "p".to_owned(), |level| format!("h{level}"));
                let same = Paragraph {
                    style: paragraph.style.clone(),
                    ..Paragraph::default()
                };
                let base = self.manuscript.paragraph_look(&same);
                let css = own(&look, &base);
                self.open_tag(&tag, paragraph, &css);
                if let Some((list, level, known)) = item {
                    // Номер заголовка становится частью текста.
                    let label = self.label(list, level, known);
                    self.write(&label, start);
                }
                self.line(paragraph, start);
                self.raw(&format!("</{tag}>\n"));
            }
        }
    }

    fn open_tag(&mut self, tag: &str, paragraph: &Paragraph, css: &str) {
        self.raw(&format!("<{tag}"));
        if let Some(class) = class(self.manuscript, paragraph) {
            self.raw(&format!(" class=\"{class}\""));
        }
        if !css.is_empty() {
            self.raw(&format!(" style=\"{css}\""));
        }
        self.raw(">");
    }

    /// Открывает пункт на нужном уровне.
    fn item(&mut self, list: usize, level: usize, known: &Level) {
        let depth = level + 1;
        self.close_lists(depth);
        if self.open.last().is_some_and(|(open, _)| *open != list) {
            self.close_lists(0);
        }
        let number = self.next(list, level);
        let (tag, kind) = match known.marker {
            Marker::Bullet => ("ul", None),
            Marker::None => ("ul", Some("none")),
            Marker::Decimal => ("ol", None),
            Marker::PaddedDecimal => ("ol", Some("decimal-leading-zero")),
            Marker::LowerLetter => ("ol", Some("lower-alpha")),
            Marker::UpperLetter => ("ol", Some("upper-alpha")),
            Marker::LowerRoman => ("ol", Some("lower-roman")),
            Marker::UpperRoman => ("ol", Some("upper-roman")),
            Marker::RussianLower | Marker::RussianUpper => ("ol", Some("cyrillic")),
        };
        if self.open.len() == depth {
            self.raw("</li><li>");
            return;
        }
        while self.open.len() < depth {
            let is_last = self.open.len() + 1 == depth;
            self.raw(&format!("<{tag}"));
            if is_last && tag == "ol" && number != 1 {
                self.raw(&format!(" start=\"{number}\""));
            }
            if let Some(kind) = kind {
                self.raw(&format!(" style=\"list-style-type:{kind}\""));
            }
            self.raw("><li>");
            self.open.push((list, tag));
        }
    }

    /// Номер пункта. Уровни глубже начинаются заново.
    fn next(&mut self, list: usize, level: usize) -> u32 {
        let starts = &self.manuscript.lists[list].levels;
        let numbers = &mut self.numbers[list];
        let number = numbers[level];
        numbers[level] = number.saturating_add(1);
        for (deeper, start) in starts.iter().enumerate().skip(level + 1) {
            numbers[deeper] = start.start;
        }
        number
    }

    /// Номер заголовка словами: «1.2. ».
    fn label(&mut self, list: usize, level: usize, known: &Level) -> String {
        self.next(list, level);
        if matches!(known.marker, Marker::Bullet | Marker::None) {
            return String::new();
        }
        let mut text = known.text.clone();
        for (place, number) in self.numbers[list].iter().take(level + 1).enumerate() {
            // Счётчик показывает следующий номер, а не текущий.
            let is_used = place == level || *number > 1;
            let number = number.saturating_sub(u32::from(is_used));
            text = text.replace(&format!("%{}", place + 1), &number.to_string());
        }
        text + " "
    }

    fn write(&mut self, text: &str, start: usize) {
        self.output.push_str(&escape_text(text));
        self.texts[start].push_str(text);
    }

    fn line(&mut self, paragraph: &Paragraph, start: usize) {
        self.pieces(paragraph, &paragraph.pieces, start, false);
    }

    fn pieces(&mut self, paragraph: &Paragraph, pieces: &[Piece], start: usize, in_link: bool) {
        for piece in pieces {
            match piece {
                Piece::Text(text, look) => self.text(paragraph, text, look, start),
                Piece::Equation(equation, side) => {
                    let source = equation.to_string();
                    self.raw(&ro_math_format::math(equation, &source, side.is_some()));
                }
                Piece::Break(Break::Line) => self.raw("<br>"),
                Piece::Break(_) => {}
                Piece::Picture(picture) => self.picture(picture),
                Piece::Field(_, inner) => self.pieces(paragraph, inner, start, in_link),
                Piece::Link(target, inner) => match address(target).filter(|_| !in_link) {
                    Some(address) => {
                        self.raw(&format!("<a href=\"{}\">", escape_attribute(&address)));
                        self.pieces(paragraph, inner, start, true);
                        self.raw("</a>");
                    }
                    None => self.pieces(paragraph, inner, start, in_link),
                },
                Piece::Note(index, _) => self.note(*index, start),
                Piece::BookmarkStart(name) => {
                    let name = escape_attribute(&anchor(name));
                    self.raw(&format!("<a id=\"{name}\"></a>"));
                }
                Piece::BookmarkEnd(_) | Piece::CommentStart(_) | Piece::CommentEnd(_) => {}
            }
        }
    }

    fn text(&mut self, paragraph: &Paragraph, text: &str, direct: &TextLook, start: usize) {
        let look = self.manuscript.text_look(paragraph, direct);
        if look.hidden == Some(true) {
            return;
        }
        let mark = look.revision.as_ref().map(|revision| match revision.kind {
            RevisionKind::Inserted => "ins",
            RevisionKind::Deleted => "del",
        });
        if let Some(mark) = mark {
            self.raw(&format!("<{mark}>"));
        }
        let base = self.manuscript.text_look(paragraph, &TextLook::default());
        let css = sheet::text(&look, &base);
        if css.is_empty() {
            self.write(text, start);
        } else {
            self.raw(&format!("<span style=\"{css}\">"));
            self.write(text, start);
            self.raw("</span>");
        }
        if let Some(mark) = mark {
            self.raw(&format!("</{mark}>"));
        }
    }

    fn picture(&mut self, picture: &Picture) {
        if !matches!(picture.extension, "png" | "jpeg" | "gif" | "bmp") {
            self.notice(Phrase::new(
                "Рисунки EMF, WMF и TIFF браузеры не показывают, на страницу они не попали",
                "Browsers do not show EMF, WMF and TIFF pictures, they were left out of the page",
            ));
            return;
        }
        let pixels = |twips: i32| (f64::from(twips) / 15.0).round().max(1.0);
        self.output.push_str(&format!(
            "<img alt=\"{}\" width=\"{}\" height=\"{}\" src=\"data:image/{};base64,",
            escape_attribute(&picture.description),
            pixels(picture.width),
            pixels(picture.height),
            picture.extension
        ));
        base64::encode(&picture.data, &mut self.output);
        self.output.push_str("\">");
    }

    fn note(&mut self, index: usize, start: usize) {
        if index >= self.manuscript.notes.len() {
            return;
        }
        let known = self.cited.iter().position(|note| *note == index);
        let number = known.unwrap_or_else(|| {
            self.cited.push(index);
            self.cited.len() - 1
        }) + 1;
        self.raw(&format!(
            "<sup><a id=\"ref{number}\" href=\"#note{number}\">"
        ));
        self.write(&number.to_string(), start);
        self.raw("</a></sup>");
    }

    /// Сноски в конце страницы. Сноски внутри сносок добавляются следом.
    fn footnotes(&mut self, language: Language) {
        if self.cited.is_empty() {
            return;
        }
        let title = language.pick("Сноски", "Notes");
        self.raw(&format!(
            "<section class=\"notes\" aria-label=\"{title}\">\n"
        ));
        let mut done = 0;
        while let Some(index) = self.cited.get(done).copied() {
            done += 1;
            let manuscript = self.manuscript;
            let note = &manuscript.notes[index];
            let start = self.texts.len();
            self.texts.push(String::new());
            self.raw(&format!("<p id=\"note{done}\"><a href=\"#ref{done}\">"));
            let mark = match note.kind {
                NoteKind::Footnote => format!("{done}. "),
                NoteKind::Endnote => format!("[{done}] "),
            };
            self.write(&mark, start);
            self.raw("</a></p>\n");
            self.blocks(&note.blocks);
        }
        self.raw("</section>\n");
    }
}

/// Свойства абзаца, если они отличаются от заданных классом.
fn own(look: &ro_manuscript::ParagraphLook, base: &ro_manuscript::ParagraphLook) -> String {
    let css = sheet::paragraph(look);
    match css == sheet::paragraph(base) {
        true => String::new(),
        false => css,
    }
}
