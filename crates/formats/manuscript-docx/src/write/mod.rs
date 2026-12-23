//! Сборка нового DOCX.

mod body;
mod look;
mod parts;
mod picture;
mod section;
mod styles;
mod table;

use ro_codecs::Limits;
use ro_manuscript::{Manuscript, NoteKind};
use ro_opc::{OpcError, Package};

use body::{Region, Writer};
use parts::{Parts, WORD};

/// Собирает файл. Он проходит то же чтение, что и любой чужой DOCX.
pub fn write(manuscript: &Manuscript, limits: &Limits) -> Result<Vec<u8>, OpcError> {
    let mut parts = Parts::default();
    let mut body = Writer::new(manuscript, &mut parts, Region::Body);
    body.document();
    let (text, related) = body.finish();
    let mut document = related;
    document.push(("styles".into(), "styles.xml".into(), false));
    parts.xml("word/styles.xml", "styles", styles::styles(manuscript));
    if !manuscript.lists.is_empty() {
        document.push(("numbering".into(), "numbering.xml".into(), false));
        parts.xml(
            "word/numbering.xml",
            "numbering",
            styles::numbering(&manuscript.lists),
        );
    }
    for (kind, name, item) in [
        (NoteKind::Footnote, "footnotes", "footnote"),
        (NoteKind::Endnote, "endnotes", "endnote"),
    ] {
        if manuscript.notes.iter().any(|note| note.kind == kind) {
            document.push((name.into(), format!("{name}.xml"), false));
            notes(manuscript, &mut parts, kind, name, item);
        }
    }
    if !manuscript.comments.is_empty() {
        document.push(("comments".into(), "comments.xml".into(), false));
        comments(manuscript, &mut parts);
    }
    document.push(("settings".into(), "settings.xml".into(), false));
    parts.xml("word/settings.xml", "settings", settings(manuscript));
    parts.main(
        format!("<w:document {WORD}><w:body>{text}</w:body></w:document>"),
        &document,
    );
    let mut package = Package::from_parts(parts.finish(), *limits)?;
    ro_properties_format::write(&mut package, &manuscript.properties)?;
    package.to_bytes()
}

fn notes(manuscript: &Manuscript, parts: &mut Parts, kind: NoteKind, name: &str, item: &str) {
    let mut writer = Writer::new(manuscript, parts, Region::Note(kind));
    // Две служебные записи с чертой над сносками обязательны для Word.
    for (id, mark) in [(-1, "separator"), (0, "continuationSeparator")] {
        writer.raw(&format!(
            "<w:{item} w:type=\"{mark}\" w:id=\"{id}\"><w:p><w:r><w:{mark}/></w:r></w:p></w:{item}>"
        ));
    }
    for (index, note) in manuscript.notes.iter().enumerate() {
        if note.kind != kind {
            continue;
        }
        writer.raw(&format!("<w:{item} w:id=\"{}\">", index + 1));
        writer.note_mark();
        writer.blocks(&note.blocks);
        writer.raw(&format!("</w:{item}>"));
    }
    let (text, related) = writer.finish();
    let text = format!("<w:{name} {WORD}>{text}</w:{name}>");
    parts.xml(&format!("word/{name}.xml"), name, text);
    parts.relate(&format!("word/_rels/{name}.xml.rels"), &related);
}

fn comments(manuscript: &Manuscript, parts: &mut Parts) {
    let mut writer = Writer::new(manuscript, parts, Region::Comment);
    for (index, comment) in manuscript.comments.iter().enumerate() {
        let date = look::date(&comment.date);
        writer.raw(&format!(
            "<w:comment w:id=\"{index}\" w:author=\"{}\" w:initials=\"{}\"{date}>",
            ro_codecs::xml::escape_attribute(&comment.author),
            ro_codecs::xml::escape_attribute(&comment.initials),
        ));
        writer.blocks(&comment.blocks);
        writer.raw("</w:comment>");
    }
    let (text, related) = writer.finish();
    let text = format!("<w:comments {WORD}>{text}</w:comments>");
    parts.xml("word/comments.xml", "comments", text);
    parts.relate("word/_rels/comments.xml.rels", &related);
}

fn settings(manuscript: &Manuscript) -> String {
    let mut inner = String::new();
    if let Some(step) = manuscript.tab_step.filter(|step| *step > 0) {
        inner += &format!("<w:defaultTabStop w:val=\"{}\"/>", step.min(31_680));
    }
    if manuscript.has_even {
        inner += "<w:evenAndOddHeaders/>";
    }
    let has = |kind| manuscript.notes.iter().any(|note| note.kind == kind);
    for (kind, name, item) in [
        (NoteKind::Footnote, "footnotePr", "footnote"),
        (NoteKind::Endnote, "endnotePr", "endnote"),
    ] {
        if has(kind) {
            inner += &format!("<w:{name}><w:{item} w:id=\"-1\"/><w:{item} w:id=\"0\"/></w:{name}>");
        }
    }
    // Режим вёрстки Word 2013 и новее, иначе файл откроется «ограниченно».
    inner += "<w:compat><w:compatSetting w:name=\"compatibilityMode\" \
              w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat>";
    format!("<w:settings {WORD}>{inner}</w:settings>")
}
