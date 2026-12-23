//! Поля, у которых в Word есть двойник. Остальные остаются своим текстом.

use ro_codecs::xml::NodeId;
use ro_odf::Part;

use super::inline::bookmark;

pub(super) fn code(part: &Part, node: NodeId) -> Option<String> {
    let ("text", name) = part.name(node) else {
        return None;
    };
    let is_fixed = part.flag(node, "text:fixed");
    let code = match name {
        // Номер соседней страницы Word одним полем не покажет.
        "page-number" if part.number(node, "text:page-adjust").unwrap_or(0) == 0 => "PAGE",
        "page-count" => "NUMPAGES",
        "word-count" => "NUMWORDS",
        "character-count" => "NUMCHARS",
        "title" if !is_fixed => "TITLE",
        "subject" if !is_fixed => "SUBJECT",
        "keywords" if !is_fixed => "KEYWORDS",
        "description" if !is_fixed => "COMMENTS",
        "initial-creator" if !is_fixed => "AUTHOR",
        "creator" if !is_fixed => "LASTSAVEDBY",
        "file-name" if !is_fixed => "FILENAME",
        "sequence" => {
            let name = part.attribute(node, "text:name")?;
            return Some(format!("SEQ {} \\* ARABIC", bookmark(&name)));
        }
        "bookmark-ref" | "reference-ref" => {
            let name = bookmark(&part.attribute(node, "text:ref-name")?);
            let kind = part.attribute(node, "text:reference-format");
            return Some(match kind.as_deref() {
                Some("page") => format!("PAGEREF {name} \\h"),
                Some("direction") => format!("REF {name} \\p \\h"),
                Some("text") | None => format!("REF {name} \\h"),
                Some(_) => format!("REF {name} \\r \\h"),
            });
        }
        _ => return None,
    };
    Some(code.to_owned())
}
