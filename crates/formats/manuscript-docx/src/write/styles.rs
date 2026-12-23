//! Стили и списки.

use ro_codecs::xml::escape_attribute;
use ro_manuscript::{Level, List, Manuscript, Marker, Style, StyleKind};

use super::look;
use super::parts::WORD;

pub(super) fn styles(manuscript: &Manuscript) -> String {
    let mut output = format!(
        "<w:styles {WORD}><w:docDefaults><w:rPrDefault>{}</w:rPrDefault><w:pPrDefault><w:pPr>{}</w:pPr></w:pPrDefault></w:docDefaults>",
        look::properties(&manuscript.text),
        look::paragraph(None, &manuscript.paragraph)
    );
    let is_default = |style: &Style| style.is_default && style.kind == StyleKind::Paragraph;
    if !manuscript.styles.iter().any(is_default) {
        output += "<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>";
    }
    for style in &manuscript.styles {
        output += &one(style);
    }
    output + "</w:styles>"
}

fn one(style: &Style) -> String {
    let kind = match style.kind {
        StyleKind::Paragraph => "paragraph",
        StyleKind::Character => "character",
    };
    let default = match style.is_default {
        true => " w:default=\"1\"",
        false => "",
    };
    let mut output = format!(
        "<w:style w:type=\"{kind}\"{default} w:styleId=\"{}\"><w:name w:val=\"{}\"/>",
        escape_attribute(&style.id),
        escape_attribute(&style.name)
    );
    for (name, value) in [("basedOn", &style.parent), ("next", &style.next)] {
        // Стиль, основанный на самом себе, Word считает повреждением.
        if let Some(value) = value
            .as_ref()
            .filter(|value| name == "next" || **value != style.id)
        {
            output += &format!("<w:{name} w:val=\"{}\"/>", escape_attribute(value));
        }
    }
    output += "<w:qFormat/>";
    if style.kind == StyleKind::Paragraph {
        let inner = look::paragraph(None, &style.paragraph);
        if !inner.is_empty() {
            output += &format!("<w:pPr>{inner}</w:pPr>");
        }
    }
    output + &look::properties(&style.text) + "</w:style>"
}

pub(super) fn numbering(lists: &[List]) -> String {
    let mut output = format!("<w:numbering {WORD}>");
    for (index, list) in lists.iter().enumerate() {
        output += &format!(
            "<w:abstractNum w:abstractNumId=\"{index}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"
        );
        let levels = list.levels.iter().take(usize::from(List::LEVELS));
        for (place, level) in levels.enumerate() {
            output += &self::level(place, level);
        }
        output += "</w:abstractNum>";
    }
    for index in 0..lists.len() {
        output += &format!(
            "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{index}\"/></w:num>",
            index + 1
        );
    }
    output + "</w:numbering>"
}

fn level(place: usize, level: &Level) -> String {
    let marker = match level.marker {
        Marker::Bullet => "bullet",
        Marker::Decimal => "decimal",
        Marker::PaddedDecimal => "decimalZero",
        Marker::LowerLetter => "lowerLetter",
        Marker::UpperLetter => "upperLetter",
        Marker::LowerRoman => "lowerRoman",
        Marker::UpperRoman => "upperRoman",
        Marker::RussianLower => "russianLower",
        Marker::RussianUpper => "russianUpper",
        Marker::None => "none",
    };
    let look = ro_manuscript::ParagraphLook {
        start: Some(level.start_indent),
        first: Some(level.first_indent),
        ..Default::default()
    };
    format!(
        "<w:lvl w:ilvl=\"{place}\"><w:start w:val=\"{}\"/><w:numFmt w:val=\"{marker}\"/><w:lvlText w:val=\"{}\"/>\
         <w:lvlJc w:val=\"left\"/><w:pPr>{}</w:pPr>{}</w:lvl>",
        level.start.min(32_767),
        escape_attribute(&level.text),
        self::look::paragraph(None, &look),
        self::look::properties(&level.look)
    )
}
