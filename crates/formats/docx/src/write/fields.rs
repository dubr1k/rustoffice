//! Запись полей составной формой: код, разделитель и готовое значение.

use ro_codecs::xml::escape_text;
use ro_writer::{FieldPart, InlineObject, RevisionKind, TextFormat};

/// Содержимое участка `w:r` для поля или его границы. `None`, если объект —
/// не поле, код которого известен.
pub(super) fn xml(p: &str, object: &InlineObject, format: &TextFormat) -> Option<String> {
    let mark = |kind: &str| format!("<{p}fldChar {p}fldCharType=\"{kind}\"/>");
    let is_deleted = |mark: &ro_writer::RevisionMark| mark.kind == RevisionKind::Deleted;
    let (instruction, text) = match format.revision.as_ref().is_some_and(is_deleted) {
        true => ("delInstrText", "delText"),
        false => ("instrText", "t"),
    };
    let element = |name: &str, text: &str| {
        let text = escape_text(text);
        format!("<{p}{name} xml:space=\"preserve\">{text}</{p}{name}>")
    };
    let start = |code: &str| {
        let code = element(instruction, &format!(" {code} "));
        format!("{}{code}{}", mark("begin"), mark("separate"))
    };
    if let Some(code) = object.code() {
        // У отметки указателя значения нет, и разделитель Word не пишет.
        if object.label.is_empty() && code.to_uppercase().starts_with("XE ") {
            let code = element(instruction, &format!(" {code} "));
            return Some(format!("{}{code}{}", mark("begin"), mark("end")));
        }
        let label = match object.label.is_empty() {
            true => String::new(),
            false => element(text, &object.label),
        };
        return Some(format!("{}{label}{}", start(code), mark("end")));
    }
    let field = object.field.as_ref()?;
    Some(match field.part {
        FieldPart::Close => mark("end"),
        FieldPart::Open | FieldPart::Whole => start(&field.code),
    })
}
