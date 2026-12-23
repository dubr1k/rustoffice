//! Короткие имена пространств. В файле префикс может быть любым, а код всегда
//! пишет привычный: `text:p`, `fo:color`.

pub const KNOWN: [(&str, &str); 27] = [
    ("office", "urn:oasis:names:tc:opendocument:xmlns:office:1.0"),
    ("style", "urn:oasis:names:tc:opendocument:xmlns:style:1.0"),
    ("text", "urn:oasis:names:tc:opendocument:xmlns:text:1.0"),
    ("table", "urn:oasis:names:tc:opendocument:xmlns:table:1.0"),
    ("draw", "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"),
    (
        "fo",
        "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0",
    ),
    ("xlink", "http://www.w3.org/1999/xlink"),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("meta", "urn:oasis:names:tc:opendocument:xmlns:meta:1.0"),
    (
        "number",
        "urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0",
    ),
    (
        "svg",
        "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0",
    ),
    ("chart", "urn:oasis:names:tc:opendocument:xmlns:chart:1.0"),
    ("dr3d", "urn:oasis:names:tc:opendocument:xmlns:dr3d:1.0"),
    ("math", "http://www.w3.org/1998/Math/MathML"),
    ("form", "urn:oasis:names:tc:opendocument:xmlns:form:1.0"),
    ("script", "urn:oasis:names:tc:opendocument:xmlns:script:1.0"),
    (
        "presentation",
        "urn:oasis:names:tc:opendocument:xmlns:presentation:1.0",
    ),
    (
        "smil",
        "urn:oasis:names:tc:opendocument:xmlns:smil-compatible:1.0",
    ),
    (
        "anim",
        "urn:oasis:names:tc:opendocument:xmlns:animation:1.0",
    ),
    (
        "manifest",
        "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0",
    ),
    ("config", "urn:oasis:names:tc:opendocument:xmlns:config:1.0"),
    ("ooo", "http://openoffice.org/2004/office"),
    ("tableooo", "http://openoffice.org/2009/table"),
    ("of", "urn:oasis:names:tc:opendocument:xmlns:of:1.2"),
    ("xml", "http://www.w3.org/XML/1998/namespace"),
    (
        "loext",
        "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0",
    ),
    (
        "calcext",
        "urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0",
    ),
];

/// Привычный префикс пространства. Пустая строка — пространство неизвестно.
pub fn prefix(address: &str) -> &'static str {
    let mut known = KNOWN.iter();
    known
        .find(|(_, own)| *own == address)
        .map_or("", |(prefix, _)| prefix)
}
