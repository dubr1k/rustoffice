//! Части пакета: типы содержимого, связи и рисунки без повторов.

use std::collections::BTreeMap;
use std::sync::Arc;

use ro_codecs::xml::escape_attribute;
use ro_manuscript::Picture;

const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
pub(super) const WORD: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
     xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" \
     xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";

/// Вид связи, цель и признак внешнего адреса. Номер связи — место в списке.
pub(super) type Relation = (String, String, bool);

#[derive(Default)]
pub(super) struct Parts {
    parts: Vec<(String, Vec<u8>)>,
    overrides: String,
    extensions: BTreeMap<&'static str, ()>,
    media: Vec<(Arc<[u8]>, String)>,
    drawings: u32,
    marks: u32,
}

impl Parts {
    pub fn xml(&mut self, name: &str, kind: &str, body: String) {
        self.overrides +=
            &format!("<Override PartName=\"/{name}\" ContentType=\"{TYPE}.{kind}+xml\"/>");
        self.parts
            .push((name.to_owned(), (HEADER.to_owned() + &body).into_bytes()));
    }

    pub fn main(&mut self, body: String, related: &[Relation]) {
        self.xml("word/document.xml", "document.main", body);
        self.relate("word/_rels/document.xml.rels", related);
    }

    pub fn relate(&mut self, name: &str, related: &[Relation]) {
        if related.is_empty() {
            return;
        }
        let mut items = String::new();
        for (index, (kind, target, is_external)) in related.iter().enumerate() {
            let mode = match is_external {
                true => " TargetMode=\"External\"",
                false => "",
            };
            items += &format!(
                "<Relationship Id=\"rId{}\" Type=\"{REL}/{kind}\" Target=\"{}\"{mode}/>",
                index + 1,
                escape_attribute(target)
            );
        }
        let text = format!(
            "{HEADER}<Relationships xmlns=\"{PACKAGE}/relationships\">{items}</Relationships>"
        );
        self.parts.push((name.to_owned(), text.into_bytes()));
    }

    /// Имя колонтитула, который ещё не занят.
    pub fn band(&mut self, kind: &str) -> String {
        let start = format!("word/{kind}");
        let taken = self
            .parts
            .iter()
            .filter(|(name, _)| name.starts_with(&start));
        format!("{kind}{}.xml", taken.count() + 1)
    }

    /// Кладёт рисунок и возвращает путь относительно `word/`.
    pub fn picture(&mut self, picture: &Picture) -> String {
        let same = self.media.iter().find(|(data, _)| *data == picture.data);
        if let Some((_, name)) = same {
            return name.clone();
        }
        let name = format!("media/image{}.{}", self.media.len() + 1, picture.extension);
        self.extensions.insert(picture.extension, ());
        self.parts
            .push((format!("word/{name}"), picture.data.to_vec()));
        self.media.push((picture.data.clone(), name.clone()));
        name
    }

    /// Номер рисунка внутри документа.
    pub fn drawing(&mut self) -> u32 {
        self.drawings += 1;
        self.drawings
    }

    /// Номер исправления или закладки. В документе они не повторяются.
    pub fn mark(&mut self) -> u32 {
        self.marks += 1;
        self.marks
    }

    pub fn finish(mut self) -> Vec<(String, Vec<u8>)> {
        let mut defaults = String::new();
        for extension in self.extensions.keys() {
            let kind = match *extension {
                "emf" => "image/x-emf",
                "wmf" => "image/x-wmf",
                other => &format!("image/{other}"),
            };
            defaults += &format!("<Default Extension=\"{extension}\" ContentType=\"{kind}\"/>");
        }
        let types = format!(
            "{HEADER}<Types xmlns=\"{PACKAGE}/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/>{defaults}{}</Types>",
            self.overrides
        );
        let main = [(
            "officeDocument".to_owned(),
            "word/document.xml".to_owned(),
            false,
        )];
        self.relate("_rels/.rels", &main);
        // Типы содержимого по соглашению стоят в начале архива.
        self.parts
            .insert(0, ("[Content_Types].xml".into(), types.into_bytes()));
        self.parts
    }
}
