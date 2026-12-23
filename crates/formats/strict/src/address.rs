//! Адреса пространств имён и видов отношений.

const STRICT: &str = "http://purl.oclc.org/ooxml/";
const USUAL: &str = "http://schemas.openxmlformats.org/";

/// Обычный адрес вместо строгого. `None` — адрес другой.
pub fn usual(address: &str) -> Option<String> {
    let rest = address.strip_prefix(STRICT)?;
    let (family, rest) = rest.split_once('/')?;
    // Эти виды отношений относятся к пакету, а не к документу.
    if let Some(kind) = rest.strip_prefix("relationships/metadata/") {
        return Some(format!("{USUAL}package/2006/relationships/metadata/{kind}"));
    }
    let rest = rest
        .replace("extendedProperties", "extended-properties")
        .replace("customProperties", "custom-properties");
    Some(format!("{USUAL}{family}/2006/{rest}"))
}

/// Места строгих адресов в открывающем теге и чем их заменить.
pub fn replacements(tag: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let found = tag.match_indices(STRICT);
    found
        .filter_map(|(start, _)| {
            let quote = tag[..start].chars().next_back()?;
            if quote != '"' && quote != '\'' {
                return None;
            }
            let end = start + tag[start..].find(quote)?;
            Some((start..end, usual(&tag[start..end])?))
        })
        .collect()
}
