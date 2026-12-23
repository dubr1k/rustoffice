//! Разбор кода поля: имя, слова и ключи.

/// Разобранный код поля.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Code {
    /// Имя прописными буквами.
    pub name: String,
    pub words: Vec<String>,
    /// Ключи строчными буквами и слово, которое стоит за ключом.
    switches: Vec<(String, Option<String>)>,
}

impl Code {
    pub fn parse(text: &str) -> Self {
        let mut output = Self::default();
        let mut tokens = tokens(text).into_iter().peekable();
        while let Some((token, is_quoted)) = tokens.next() {
            match token.strip_prefix('\\').filter(|_| !is_quoted) {
                Some(key) if !key.is_empty() => {
                    let is_value = |next: &(String, bool)| next.1 || !next.0.starts_with('\\');
                    let value = tokens.next_if(is_value).map(|(value, _)| value);
                    output.switches.push((key.to_lowercase(), value));
                }
                _ if output.name.is_empty() => output.name = token.to_uppercase(),
                _ => output.words.push(token),
            }
        }
        output
    }

    /// Ключи по порядку вместе со значениями.
    pub fn switches(&self) -> impl Iterator<Item = (&str, Option<&str>)> {
        let all = self.switches.iter();
        all.map(|(key, value)| (key.as_str(), value.as_deref()))
    }

    pub fn has(&self, key: &str) -> bool {
        self.switches.iter().any(|(own, _)| own == key)
    }

    pub fn value(&self, key: &str) -> Option<&str> {
        let mut all = self.switches.iter().filter(|(own, _)| own == key);
        all.find_map(|(_, value)| value.as_deref())
    }

    /// Все значения ключа: у поля бывает несколько `\*`.
    pub fn values(&self, key: &str) -> impl Iterator<Item = &str> {
        let all = self.switches.iter().filter(move |(own, _)| own == key);
        all.filter_map(|(_, value)| value.as_deref())
    }

    /// Первое слово кода. Ключ `\h` значения не берёт, поэтому слово после
    /// него тоже считается.
    pub fn first(&self) -> Option<&str> {
        let flags = ["h", "n", "p", "r", "w"];
        let stray = self.switches.iter();
        let mut stray = stray.filter(|(key, _)| flags.contains(&key.as_str()));
        let word = self.words.first().map(String::as_str);
        word.or_else(|| stray.find_map(|(_, value)| value.as_deref()))
    }

    /// Слово в кавычках, готовое для кода поля.
    pub fn quoted(text: &str) -> String {
        let clean = text.chars().filter(|symbol| !symbol.is_control());
        let mut output = String::from("\"");
        for symbol in clean {
            if matches!(symbol, '"' | '\\') {
                output.push('\\');
            }
            output.push(symbol);
        }
        output.push('"');
        output
    }
}

/// Слова кода и признак кавычек. Внутри кавычек `\\` и `\"` — сами знаки.
fn tokens(text: &str) -> Vec<(String, bool)> {
    let mut output = Vec::new();
    let mut symbols = text.chars().peekable();
    while let Some(symbol) = symbols.next() {
        if symbol.is_whitespace() {
            continue;
        }
        let mut token = String::new();
        if matches!(symbol, '"' | '“' | '”') {
            while let Some(symbol) = symbols.next() {
                match symbol {
                    '"' | '“' | '”' => break,
                    '\\' => token.extend(
                        symbols
                            .next_if(|next| "\\\"".contains(*next))
                            .or(Some('\\')),
                    ),
                    _ => token.push(symbol),
                }
            }
            output.push((token, true));
            continue;
        }
        token.push(symbol);
        // Ключ состоит из одного знака: `\o"1-3"` и `\*MERGEFORMAT`.
        if symbol == '\\' {
            token.extend(symbols.next_if(|next| !next.is_whitespace()));
        } else {
            while let Some(next) = symbols.next_if(|next| !next.is_whitespace() && *next != '"') {
                token.push(next);
            }
        }
        output.push((token, false));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_splits_into_name_words_and_switches() {
        let code = Code::parse(r#" toc \o "1-3" \h \z \u \* MERGEFORMAT "#);
        assert_eq!(code.name, "TOC");
        assert_eq!(code.value("o"), Some("1-3"));
        assert!(code.has("h") && code.has("u") && !code.has("n"));
        assert_eq!(code.values("*").collect::<Vec<_>>(), ["MERGEFORMAT"]);
        let code = Code::parse(r"PAGEREF \h _Toc1");
        assert_eq!(code.first(), Some("_Toc1"));
        let entry = r#"Путь "C:\x""#;
        let code = Code::parse(&format!("XE {}", Code::quoted(entry)));
        assert_eq!(code.words, [entry]);
    }
}
