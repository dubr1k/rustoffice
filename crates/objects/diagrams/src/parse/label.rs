//! Подпись: переводы строк, теги и коды символов.

/// Подпись без кавычек и разметки. HTML не исполняется, теги отбрасываются.
pub fn clean(text: &str) -> String {
    let text = text.trim();
    let text = match text.strip_prefix('"').and_then(|own| own.strip_suffix('"')) {
        Some(inner) => inner.trim(),
        None => text,
    };
    // `текст` внутри кавычек — запись Markdown.
    let marked = text.strip_prefix('`').and_then(|own| own.strip_suffix('`'));
    let marks = marked.map(|own| own.replace("**", "").replace("__", ""));
    let text = marks.as_deref().unwrap_or(text);
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['<', '#', '&']) {
        output.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(tag) = tag(rest) {
            let name = rest[1..tag - 1].trim_matches(['/', ' ']);
            if name.eq_ignore_ascii_case("br") {
                output.push('\n');
            }
            rest = &rest[tag..];
        } else if let Some((symbol, size)) = entity(rest).filter(|_| !rest.starts_with('<')) {
            output.push(symbol);
            rest = &rest[size..];
        } else {
            output.push_str(&rest[..1]);
            rest = &rest[1..];
        }
    }
    output.push_str(rest);
    let output = output.replace("\\n", "\n");
    let lines: Vec<&str> = output.lines().map(str::trim).collect();
    lines.join("\n").trim().to_owned()
}

/// Длина тега в начале текста. Одиночный знак `<` тегом не считается.
fn tag(text: &str) -> Option<usize> {
    let inner = text.strip_prefix('<')?;
    let end = inner.find('>')?;
    let name = inner[..end].trim_start_matches('/');
    let is_tag = name.starts_with(|first: char| first.is_ascii_alphabetic());
    (is_tag && !inner[..end].contains('<')).then_some(end + 2)
}

/// Символ, записанный кодом: `#quot;`, `#35;`, `&amp;`.
fn entity(text: &str) -> Option<(char, usize)> {
    let inner = text.strip_prefix("&#").or_else(|| text.get(1..))?;
    let start = text.len() - inner.len();
    let end = inner.find(';').filter(|end| (1..=8).contains(end))?;
    let name = &inner[..end];
    let symbol = match name {
        "quot" => '"',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "nbsp" => '\u{A0}',
        _ => {
            let code = match name.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => name.parse().ok()?,
            };
            char::from_u32(code).filter(|symbol| !symbol.is_control())?
        }
    };
    Some((symbol, start + end + 1))
}
