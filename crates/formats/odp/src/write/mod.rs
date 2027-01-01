//! Запись презентации.

mod look;
mod page;
mod shape;
mod shows;
mod table;
mod text;
mod timing;

use std::collections::HashMap;
use std::sync::Arc;

use ro_codecs::{Limits, raster};
use ro_i18n::Phrase;
use ro_odf::{Bundle, Family, OdfError, OdfFile, attribute, setting};
use ro_slides::shapes::Theme;
use ro_slides::{Presentation, Shape, Slide};

use crate::read;
use crate::units::length;

/// Байты рисунка или записи по имени части.
type Resource<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

struct Writer<'a> {
    deck: &'a Presentation,
    resource: Resource<'a>,
    /// Тема записываемой страницы: OpenDocument хранит готовые цвета.
    theme: Theme,
    bundle: Bundle,
    /// Автоматические стили: слайдов и образцов.
    automatic: [String; 2],
    /// Пишется ли сейчас образец.
    in_master: bool,
    known: HashMap<String, String>,
    /// Общие стили, градиенты, штриховки и пунктиры.
    common: String,
    named: HashMap<String, String>,
    masters: String,
    fonts: Vec<String>,
    /// Сколько записей звука и видео уже добавлено.
    records: usize,
    tracks: HashMap<ro_slides::ShapeId, usize>,
    /// Имена образцов по номеру макета.
    names: Vec<String>,
    /// Текст фигур слайда: по нему сверяется записанное.
    said: String,
    notices: Vec<Phrase>,
}

/// Записывает презентацию, читает её обратно и сверяет слайды.
pub fn write(
    deck: &Presentation,
    resource: Resource<'_>,
    limits: &Limits,
) -> Result<(Vec<u8>, Vec<Phrase>), OdfError> {
    let mut writer = Writer {
        deck,
        resource,
        theme: Theme::default(),
        bundle: Bundle::default(),
        automatic: Default::default(),
        in_master: true,
        known: HashMap::new(),
        common: String::new(),
        named: HashMap::new(),
        masters: String::new(),
        fonts: Vec::new(),
        records: 0,
        tracks: HashMap::new(),
        names: Vec::new(),
        said: String::new(),
        notices: Vec::new(),
    };
    writer.masters();
    writer.in_master = false;
    let mut said = Vec::with_capacity(deck.slides.len());
    let mut slides = String::new();
    let mut declared = String::new();
    for (index, slide) in deck.slides.iter().enumerate() {
        writer.said.clear();
        slides += &writer.slide(index, slide, &mut declared);
        said.push(std::mem::take(&mut writer.said));
    }
    let settings = writer.settings()?;
    let fonts = writer.font_faces();
    let [content, common] = &writer.automatic;
    let content = format!(
        "{fonts}<office:automatic-styles>{content}</office:automatic-styles><office:body>\
         <office:presentation>{declared}{slides}{settings}\
         </office:presentation></office:body>",
    );
    let styles = format!(
        "{fonts}<office:styles>{}</office:styles><office:automatic-styles>\
         <style:page-layout style:name=\"PM1\"><style:page-layout-properties fo:margin-top=\"0cm\" \
         fo:margin-bottom=\"0cm\" fo:margin-left=\"0cm\" fo:margin-right=\"0cm\"{}{} \
         style:print-orientation=\"{}\"/></style:page-layout>{common}</office:automatic-styles>\
         <office:master-styles><draw:layer-set><draw:layer draw:name=\"layout\"/>\
         <draw:layer draw:name=\"background\"/><draw:layer draw:name=\"backgroundobjects\"/>\
         <draw:layer draw:name=\"controls\"/><draw:layer draw:name=\"measurelines\"/></draw:layer-set>\
         {}</office:master-styles>",
        writer.common,
        attribute("fo:page-width", &length(deck.width)),
        attribute("fo:page-height", &length(deck.height)),
        if deck.width > deck.height {
            "landscape"
        } else {
            "portrait"
        },
        writer.masters
    );
    // Без этого LibreOffice оставит из промежутков соседних абзацев больший, а
    // PowerPoint их складывает.
    let sum = setting("ParagraphSummation", "boolean", "true");
    writer.bundle.settings(&format!(
        "<config:config-item-set config:name=\"ooo:configuration-settings\">{sum}</config:config-item-set>"
    ));
    let bytes = writer
        .bundle
        .finish(Family::Slides, &content, &styles, &deck.properties)?;
    let (again, _) = read(&OdfFile::open(bytes.as_slice(), *limits)?)?;
    match is_same(deck, &said, &again) {
        true => Ok((bytes, writer.notices)),
        false => Err(OdfError::Unverified),
    }
}

/// Все слайды на месте, вместе с текстом, заметками и скрытием.
fn is_same(deck: &Presentation, said: &[String], again: &Presentation) -> bool {
    let slides = deck.slides.iter().zip(said).zip(&again.slides);
    deck.slides.len() == again.slides.len()
        && deck.same_custom_shows(again)
        && deck.show_options.loops == again.show_options.loops
        && deck.show_options.uses_timings == again.show_options.uses_timings
        && slides.into_iter().all(|((slide, said), again)| {
            let mut text = String::new();
            gather(&again.shapes, &mut text);
            slide.hidden == again.hidden
                && bare(&slide.notes) == bare(&again.notes)
                && bare(said) == bare(&text)
                && match (&slide.transition, &again.transition) {
                    (None, other) => other.is_none(),
                    (Some(own), Some(other)) => {
                        own.after == other.after
                            && (own.kind.is_none() || own.duration == other.duration)
                    }
                    (Some(own), None) => own.kind.is_none() && own.after.is_none(),
                }
        })
}

fn gather(shapes: &[Shape], output: &mut String) {
    for shape in shapes {
        let cells = shape.table.iter().flat_map(|table| &table.rows);
        let cells = cells.flat_map(|row| &row.cells);
        let cells = cells.filter(|cell| !cell.is_covered).map(|cell| &cell.text);
        for line in shape.text.iter().chain(cells).flatten() {
            *output += &line.text();
        }
        if let Some(group) = &shape.group {
            gather(&group.shapes, output);
        }
    }
}

/// Текст без пробелов и управляющих знаков: их запись может заменить.
fn bare(text: &str) -> String {
    let own = text.chars();
    own.filter(|symbol| !symbol.is_whitespace() && !symbol.is_control())
        .collect()
}

impl Writer<'_> {
    fn notice(&mut self, notice: Phrase) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }

    /// Имя автоматического стиля с таким содержимым. `body` начинается с
    /// атрибутов после семейства.
    fn style(&mut self, start: &str, family: &str, body: &str) -> String {
        let key = format!("{}{family}{body}", self.in_master);
        if let Some(name) = self.known.get(&key) {
            return name.clone();
        }
        let start = if self.in_master {
            format!("M{start}")
        } else {
            start.to_owned()
        };
        let name = format!("{start}{}", self.known.len() + 1);
        self.automatic[usize::from(self.in_master)] += &format!(
            "<style:style style:name=\"{name}\" style:family=\"{family}\"{body}</style:style>"
        );
        self.known.insert(key, name.clone());
        name
    }

    /// Имя общего описания: градиента, штриховки, пунктира. `body` начинается
    /// с атрибутов после имени.
    fn describe(&mut self, element: &str, start: &str, body: &str) -> String {
        let key = format!("{element}{body}");
        if let Some(name) = self.named.get(&key) {
            return name.clone();
        }
        let name = format!("{start}{}", self.named.len() + 1);
        self.common += &format!("<draw:{element} draw:name=\"{name}\"{body}");
        self.named.insert(key, name.clone());
        name
    }

    fn font(&mut self, name: &str) -> String {
        let name = self.theme.font(name).unwrap_or(name).to_owned();
        if !self.fonts.contains(&name) {
            self.fonts.push(name.clone());
        }
        name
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
                attribute("style:name", font),
                attribute("svg:font-family", &family)
            );
        }
        output + "</office:font-face-decls>"
    }

    /// Адрес рисунка в новом архиве и его байты.
    fn picture(&mut self, name: &str) -> Option<(String, Arc<[u8]>)> {
        let added = self
            .deck
            .media
            .get(name)
            .map(|media| Arc::clone(&media.bytes));
        let data = added.or_else(|| Some((self.resource)(name)?.into()))?;
        let extension = raster::sniff(&data).map(str::to_owned).or_else(|| {
            let own = name.rsplit_once('.')?.1.to_ascii_lowercase();
            matches!(own.as_str(), "svg" | "emf" | "wmf").then_some(own)
        })?;
        Some((self.bundle.picture(&data, &extension), data))
    }

    /// Страница, тема которой действует дальше.
    fn enter(&mut self, page: &Slide) {
        self.theme = self.deck.theme(page).into_owned();
    }
}
