//! Запись текста OpenDocument.

mod changes;
mod flow;
mod inline;
mod look;
mod page;
mod styles;
mod table;

use std::collections::HashMap;

use ro_codecs::Limits;
use ro_i18n::Phrase;
use ro_manuscript::Manuscript;
use ro_odf::{Bundle, Family, OdfError, OdfFile};

use crate::read;

struct Writer<'a> {
    manuscript: &'a Manuscript,
    output: String,
    bundle: Bundle,
    /// Автоматические стили: содержимое элемента и присвоенное имя.
    automatic: Vec<(String, String)>,
    known: HashMap<String, String>,
    /// Стили страниц и колонтитулов лежат в другой части.
    layouts: String,
    masters: String,
    fonts: Vec<String>,
    /// Описания исправлений стоят в начале текста.
    regions: String,
    region_count: usize,
    /// Имена счётчиков, которые нужно объявить.
    sequences: Vec<String>,
    /// Последний кусок каждого списка: следующий продолжит его счёт.
    runs: HashMap<usize, String>,
    run_count: usize,
    /// Колонтитулы: исправления и примечания в них не записываются.
    in_band: bool,
    notices: Vec<Phrase>,
}

/// Записывает документ, читает его обратно и сверяет текст.
pub fn write(manuscript: &Manuscript, limits: &Limits) -> Result<(Vec<u8>, Vec<Phrase>), OdfError> {
    let mut writer = Writer {
        manuscript,
        output: String::new(),
        bundle: Bundle::default(),
        automatic: Vec::new(),
        known: HashMap::new(),
        layouts: String::new(),
        masters: String::new(),
        fonts: Vec::new(),
        regions: String::new(),
        region_count: 0,
        sequences: Vec::new(),
        runs: HashMap::new(),
        run_count: 0,
        in_band: false,
        notices: Vec::new(),
    };
    writer.masters();
    let mut common = writer.styles();
    common += &writer.outline();
    // Колонтитулы ссылаются на свои автоматические стили.
    let bands = std::mem::take(&mut writer.automatic);
    writer.known.clear();
    writer.runs.clear();
    writer.lists();
    writer.body();
    let content = writer.content();
    let fonts = writer.font_faces();
    let styles = format!(
        "{fonts}<office:styles>{common}</office:styles><office:automatic-styles>{}{}</office:automatic-styles>\
         <office:master-styles>{}</office:master-styles>",
        writer.layouts,
        joined(&bands),
        writer.masters
    );
    let bytes = writer.bundle.finish(
        Family::Text,
        &format!("{fonts}{content}"),
        &styles,
        &manuscript.properties,
    )?;
    let (again, _) = read(&OdfFile::open(bytes.as_slice(), *limits)?)?;
    let bands = again.band_texts();
    let mut own = manuscript.band_texts().into_iter();
    // Разрыв страницы внутри абзаца делит его на два, поэтому сверяется текст
    // без границ абзацев.
    if solid(&again.texts()) != solid(&manuscript.texts()) || !own.all(|text| bands.contains(&text))
    {
        return Err(OdfError::Unverified);
    }
    Ok((bytes, writer.notices))
}

fn joined(styles: &[(String, String)]) -> String {
    styles.iter().map(|(text, _)| text.as_str()).collect()
}

fn solid(texts: &[String]) -> String {
    let symbols = texts.iter().flat_map(|text| text.chars());
    symbols.filter(|symbol| !symbol.is_whitespace()).collect()
}

impl Writer<'_> {
    fn raw(&mut self, text: &str) {
        self.output.push_str(text);
    }

    fn notice(&mut self, notice: Phrase) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }

    /// Имя автоматического стиля с таким содержимым. `body` начинается с
    /// атрибутов после имени: ` style:family="text"><…`.
    fn automatic(&mut self, start: &str, element: &str, body: &str) -> String {
        let key = format!("{element}{body}");
        if let Some(name) = self.known.get(&key) {
            return name.clone();
        }
        // Стили двух частей не должны совпасть именами: так их проще читать.
        let part = if self.in_band { "M" } else { "" };
        let name = format!("{part}{start}{}", self.automatic.len() + 1);
        let text = format!("<{element} style:name=\"{name}\"{body}</{element}>");
        self.automatic.push((text, name.clone()));
        self.known.insert(key, name.clone());
        name
    }

    fn content(&mut self) -> String {
        let text = std::mem::take(&mut self.output);
        let mut before = String::new();
        if !self.regions.is_empty() {
            before += &format!(
                "<text:tracked-changes>{}</text:tracked-changes>",
                self.regions
            );
        }
        if !self.sequences.is_empty() {
            before += "<text:sequence-decls>";
            for name in &self.sequences {
                before += &format!(
                    "<text:sequence-decl text:display-outline-level=\"0\"{}/>",
                    ro_odf::attribute("text:name", name)
                );
            }
            before += "</text:sequence-decls>";
        }
        format!(
            "<office:automatic-styles>{}</office:automatic-styles><office:body><office:text>{before}{text}</office:text></office:body>",
            joined(&self.automatic)
        )
    }

    fn font_faces(&self) -> String {
        let mut output = String::from("<office:font-face-decls>");
        for font in &self.fonts {
            // Имя с пробелом внутри берётся в кавычки, как в CSS.
            let family = match font.contains(' ') {
                true => format!("'{font}'"),
                false => font.clone(),
            };
            output += &format!(
                "<style:font-face{}{}/>",
                ro_odf::attribute("style:name", font),
                ro_odf::attribute("svg:font-family", &family)
            );
        }
        output + "</office:font-face-decls>"
    }
}
