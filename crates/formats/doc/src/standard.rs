//! Встроенные стили Word: в файле они записаны номерами, а названия зависят
//! от языка программы.

const NAMES: [(u16, &str); 87] = [
    (0, "Normal"),
    (1, "heading 1"),
    (2, "heading 2"),
    (3, "heading 3"),
    (4, "heading 4"),
    (5, "heading 5"),
    (6, "heading 6"),
    (7, "heading 7"),
    (8, "heading 8"),
    (9, "heading 9"),
    (10, "index 1"),
    (11, "index 2"),
    (12, "index 3"),
    (13, "index 4"),
    (14, "index 5"),
    (15, "index 6"),
    (16, "index 7"),
    (17, "index 8"),
    (18, "index 9"),
    (19, "toc 1"),
    (20, "toc 2"),
    (21, "toc 3"),
    (22, "toc 4"),
    (23, "toc 5"),
    (24, "toc 6"),
    (25, "toc 7"),
    (26, "toc 8"),
    (27, "toc 9"),
    (28, "Normal Indent"),
    (29, "footnote text"),
    (30, "annotation text"),
    (31, "header"),
    (32, "footer"),
    (33, "index heading"),
    (34, "caption"),
    (35, "table of figures"),
    (38, "footnote reference"),
    (39, "annotation reference"),
    (40, "line number"),
    (41, "page number"),
    (42, "endnote reference"),
    (43, "endnote text"),
    (47, "List"),
    (48, "List Bullet"),
    (49, "List Number"),
    (50, "List 2"),
    (51, "List 3"),
    (54, "List Bullet 2"),
    (55, "List Bullet 3"),
    (58, "List Number 2"),
    (59, "List Number 3"),
    (62, "Title"),
    (63, "Closing"),
    (64, "Signature"),
    (66, "Body Text"),
    (67, "Body Text Indent"),
    (68, "List Continue"),
    (74, "Subtitle"),
    (75, "Salutation"),
    (76, "Date"),
    (77, "Body Text First Indent"),
    (78, "Body Text First Indent 2"),
    (80, "Body Text 2"),
    (81, "Body Text 3"),
    (82, "Body Text Indent 2"),
    (83, "Body Text Indent 3"),
    (84, "Block Text"),
    (85, "Hyperlink"),
    (86, "FollowedHyperlink"),
    (87, "Strong"),
    (88, "Emphasis"),
    (89, "Document Map"),
    (90, "Plain Text"),
    (94, "Normal (Web)"),
    (98, "HTML Code"),
    (101, "HTML Preformatted"),
    (106, "annotation subject"),
    (153, "Balloon Text"),
    (157, "No Spacing"),
    (179, "List Paragraph"),
    (180, "Quote"),
    (181, "Intense Quote"),
    (260, "Subtle Emphasis"),
    (261, "Intense Emphasis"),
    (264, "Book Title"),
    (265, "Bibliography"),
    (266, "TOC Heading"),
];

/// Номер встроенного стиля. Регистр букв значения не имеет.
pub fn number(name: &str) -> Option<u16> {
    let known = NAMES.iter().find(|(_, own)| own.eq_ignore_ascii_case(name));
    known.map(|(number, _)| *number)
}

pub fn name(number: u16) -> Option<&'static str> {
    let place = NAMES.binary_search_by_key(&number, |(own, _)| *own).ok()?;
    Some(NAMES[place].1)
}

/// Имя стиля внутри документа, как его пишет Word: `Heading1`.
pub fn id(name: &str) -> String {
    let words = name.split(|symbol: char| !symbol.is_ascii_alphanumeric());
    let mut output = String::new();
    for word in words {
        let mut symbols = word.chars();
        output.extend(symbols.next().map(|first| first.to_ascii_uppercase()));
        output.push_str(symbols.as_str());
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_sorted_and_names_become_identifiers() {
        assert!(NAMES.is_sorted_by_key(|(number, _)| *number));
        assert_eq!(name(1).map(id).as_deref(), Some("Heading1"));
        assert_eq!(id("Normal (Web)"), "NormalWeb");
        assert_eq!(name(4094), None);
        assert_eq!(number("Heading 3"), Some(3));
    }
}
