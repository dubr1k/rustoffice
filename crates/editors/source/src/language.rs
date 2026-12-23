//! Один список для распознавания файла, диалога открытия и подписи языка.
macro_rules! languages {
    ($($kind:ident, $name:literal => [$($ext:literal),+];)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum CodeLanguage { $($kind),+ }

        impl CodeLanguage {
            pub const EXTENSIONS: &'static [&'static str] = &["md", "markdown", "mdown", $($($ext),+),+];

            pub fn detect(extension: &str) -> Option<Self> {
                match extension.to_ascii_lowercase().as_str() {
                    $($($ext)|+ => Some(Self::$kind),)+
                    _ => None,
                }
            }

            pub fn name(self) -> &'static str {
                match self { $(Self::$kind => $name,)+ }
            }
        }
    };
}

languages! {
    Plain, "TXT" => ["txt", "log"];
    Python, "Python" => ["py", "pyw", "pyi"];
    Rust, "Rust" => ["rs"];
    C, "C" => ["c", "h"];
    Cpp, "C++" => ["cpp", "cxx", "cc", "hpp", "hxx", "hh"];
    Swift, "Swift" => ["swift"];
    JavaScript, "JavaScript" => ["js", "mjs", "cjs", "jsx"];
    TypeScript, "TypeScript" => ["ts", "tsx", "mts", "cts"];
    Java, "Java" => ["java"];
    Kotlin, "Kotlin" => ["kt", "kts"];
    Go, "Go" => ["go"];
    CSharp, "C#" => ["cs"];
    Shell, "Shell" => ["sh", "bash", "zsh", "fish"];
    Sql, "SQL" => ["sql"];
    Json, "JSON" => ["json", "jsonl"];
    Yaml, "YAML" => ["yaml", "yml"];
    Toml, "TOML" => ["toml"];
}
