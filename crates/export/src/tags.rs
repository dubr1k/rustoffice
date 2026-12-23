//! Разметка HTML внутри заметки. Она чужая, поэтому понимаются только метки,
//! которые меняют вид текста, и только без параметров.

const KNOWN: [&str; 9] = ["sub", "sup", "u", "ins", "mark", "kbd", "small", "b", "i"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tag {
    Break,
    Open(&'static str),
    Close(&'static str),
    /// Пояснение автора, читателю оно не видно.
    Comment,
    /// Остаётся текстом.
    Other,
}

pub(crate) fn tag(text: &str) -> Tag {
    let text = text.trim();
    if text.starts_with("<!--") && text.ends_with("-->") {
        return Tag::Comment;
    }
    let inner = text
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'));
    let Some(inner) = inner else {
        return Tag::Other;
    };
    let known = |name: &str| {
        let mut known = KNOWN.into_iter();
        known.find(|known| known.eq_ignore_ascii_case(name.trim()))
    };
    if inner
        .trim_end_matches('/')
        .trim()
        .eq_ignore_ascii_case("br")
    {
        return Tag::Break;
    }
    match inner.strip_prefix('/') {
        Some(name) => known(name).map_or(Tag::Other, Tag::Close),
        None => known(inner).map_or(Tag::Other, Tag::Open),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_tags_are_known() {
        assert_eq!(tag("<br />"), Tag::Break);
        assert_eq!(tag("<SUB>"), Tag::Open("sub"));
        assert_eq!(tag("</sub>"), Tag::Close("sub"));
        assert_eq!(tag("<!-- план -->"), Tag::Comment);
        assert_eq!(tag("<sub onclick=x>"), Tag::Other);
        assert_eq!(tag("<script>"), Tag::Other);
    }
}
