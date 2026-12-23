//! Аргументы командной строки.
//!
//! Программа описывает ключи таблицей. По ней разбирается строка и строится
//! справка, поэтому они не расходятся.

use std::ffi::OsString;

use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

/// Ключ вида `--имя` или `--имя значение`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    pub name: &'static str,
    /// Как назвать значение в справке. `None` — значение не нужно.
    pub value: Option<Phrase>,
    pub about: Phrase,
}

impl Flag {
    pub const fn switch(name: &'static str, about: Phrase) -> Self {
        Self {
            name,
            value: None,
            about,
        }
    }

    pub const fn with(name: &'static str, value: Phrase, about: Phrase) -> Self {
        Self {
            name,
            value: Some(value),
            about,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgumentError {
    Unknown(String),
    MissingValue(String),
    UnexpectedValue(String),
    Repeated(String),
    /// Имя файла, которое нельзя записать в Юникоде.
    NotText,
}

impl Localize for ArgumentError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Unknown(name) => {
                tr!(
                    language,
                    "неизвестный ключ --{name}",
                    "unknown option --{name}"
                )
            }
            Self::MissingValue(name) => tr!(
                language,
                "ключу --{name} нужно значение",
                "option --{name} needs a value"
            ),
            Self::UnexpectedValue(name) => tr!(
                language,
                "ключ --{name} пишется без значения",
                "option --{name} takes no value"
            ),
            Self::Repeated(name) => tr!(
                language,
                "ключ --{name} указан дважды",
                "option --{name} is given twice"
            ),
            Self::NotText => tr!(
                language,
                "аргумент не является текстом Юникода",
                "an argument is not valid Unicode text"
            ),
        }
    }
}

localized_error!(ArgumentError);

/// Разобранная строка: значения по порядку и ключи.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Arguments {
    pub values: Vec<String>,
    flags: Vec<(&'static str, Option<String>)>,
}

impl Arguments {
    /// Разбирает аргументы без имени программы. Всё после `--` считается
    /// значениями, одиночный `-` означает стандартный ввод.
    pub fn parse(
        arguments: impl IntoIterator<Item = OsString>,
        known: &[Flag],
    ) -> Result<Self, ArgumentError> {
        Self::parse_with_context(arguments, known).map_err(|(error, _)| error)
    }

    /// При ошибке сохраняет распознанные ключи только для выбора языка и
    /// вида диагностики. Не выполняем команду с частично разобранной строкой.
    /// Имя файла после `--` и значение другого ключа не меняют формат ошибки.
    pub fn parse_with_context(
        arguments: impl IntoIterator<Item = OsString>,
        known: &[Flag],
    ) -> Result<Self, (ArgumentError, Self)> {
        let mut output = Self::default();
        let mut only_values = false;
        let mut error = None;
        // Сохраняем место нечитабельного значения и приоритет ошибки Юникода.
        let mut invalid_text = false;
        let mut texts = arguments.into_iter().map(|arg| {
            arg.into_string().unwrap_or_else(|_| {
                invalid_text = true;
                String::new()
            })
        });
        while let Some(text) = texts.next() {
            let body = match text.as_str() {
                "--" if !only_values => {
                    only_values = true;
                    continue;
                }
                "-h" if !only_values => "help",
                "-V" if !only_values => "version",
                text if !only_values && text.starts_with("--") => &text[2..],
                text if !only_values && text.starts_with('-') && text.len() > 1 => &text[1..],
                _ => {
                    output.values.push(text);
                    continue;
                }
            };
            let (name, attached) = match body.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (body, None),
            };
            let Some(flag) = known.iter().find(|flag| flag.name == name) else {
                error.get_or_insert_with(|| ArgumentError::Unknown(name.to_owned()));
                continue;
            };
            let value = match (flag.value, attached) {
                (None, None) => None,
                (None, Some(_)) => {
                    error.get_or_insert_with(|| ArgumentError::UnexpectedValue(name.to_owned()));
                    continue;
                }
                (Some(_), Some(value)) => Some(value),
                (Some(_), None) => {
                    let Some(value) = texts.next() else {
                        error.get_or_insert_with(|| ArgumentError::MissingValue(name.to_owned()));
                        break;
                    };
                    Some(value)
                }
            };
            output.flags.push((flag.name, value));
        }
        if invalid_text {
            error = Some(ArgumentError::NotText);
        }
        match error {
            Some(error) => Err((error, output)),
            None => Ok(output),
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(known, _)| *known == name)
    }

    /// Все значения ключа, который можно повторять.
    pub fn all(&self, name: &str) -> Vec<String> {
        let found = self.flags.iter().filter(|(known, _)| *known == name);
        found.filter_map(|(_, value)| value.clone()).collect()
    }

    /// Значение ключа, который указывают один раз.
    pub fn one(&self, name: &str) -> Result<Option<String>, ArgumentError> {
        let mut found = self.all(name).into_iter();
        match (found.next(), found.next()) {
            (_, Some(_)) => Err(ArgumentError::Repeated(name.to_owned())),
            (value, None) => Ok(value),
        }
    }

    /// Имена указанных ключей.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        self.flags.iter().map(|(name, _)| *name)
    }
}

/// Строки справки о ключах, выровненные по описанию.
pub fn describe(flags: &[Flag], language: Language) -> String {
    let left = |flag: &Flag| match flag.value {
        Some(value) => format!("--{} <{}>", flag.name, value.get(language)),
        None => format!("--{}", flag.name),
    };
    let width = flags.iter().map(|flag| left(flag).chars().count()).max();
    let width = width.unwrap_or(0);
    let lines = flags.iter().map(|flag| {
        let (left, about) = (left(flag), flag.about.get(language));
        format!("  {left:width$}  {about}\n")
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAGS: &[Flag] = &[
        Flag::switch("json", Phrase::new("ответ в JSON", "JSON output")),
        Flag::with(
            "expect",
            Phrase::new("адрес=значение", "address=value"),
            Phrase::new("ожидание", "expectation"),
        ),
    ];

    fn parse(text: &[&str]) -> Result<Arguments, ArgumentError> {
        Arguments::parse(text.iter().map(OsString::from), FLAGS)
    }

    #[test]
    fn values_and_flags_in_any_order() {
        let found = parse(&[
            "verify",
            "--expect",
            "C1=50",
            "файл",
            "--expect=D1=-5",
            "--json",
        ]);
        let found = found.unwrap();
        assert_eq!(found.values, ["verify", "файл"]);
        assert_eq!(found.all("expect"), ["C1=50", "D1=-5"]);
        assert!(found.has("json"));
        assert_eq!(
            found.one("expect"),
            Err(ArgumentError::Repeated("expect".into()))
        );
        let found = parse(&["-", "--", "--json"]).unwrap();
        assert_eq!(found.values, ["-", "--json"]);
        assert!(!found.has("json"));
    }

    #[test]
    fn mistakes_are_named() {
        assert_eq!(
            parse(&["--jsno"]),
            Err(ArgumentError::Unknown("jsno".into()))
        );
        assert_eq!(parse(&["-x"]), Err(ArgumentError::Unknown("x".into())));
        let missing = ArgumentError::MissingValue("expect".into());
        assert_eq!(parse(&["--expect"]), Err(missing));
        let extra = ArgumentError::UnexpectedValue("json".into());
        assert_eq!(parse(&["--json=1"]), Err(extra));
    }

    #[test]
    fn errors_report_only_actual_options_and_keep_the_first_problem() {
        let input = [
            "--bad",
            "--expect",
            "--json",
            "--json=extra",
            "--",
            "--json",
        ];
        let (error, options) =
            Arguments::parse_with_context(input.map(OsString::from), FLAGS).unwrap_err();
        assert_eq!(error, ArgumentError::Unknown("bad".into()));
        assert!(!options.has("json"));
        assert_eq!(options.all("expect"), ["--json"]);
        assert_eq!(options.values, ["--json"]);
    }

    #[cfg(unix)]
    #[test]
    fn invalid_bytes_do_not_consume_the_next_flag() {
        use std::os::unix::ffi::OsStringExt;

        let input = [
            "--bad".into(),
            "--expect".into(),
            OsString::from_vec(vec![0xff]),
            "--json".into(),
        ];
        let (error, options) = Arguments::parse_with_context(input, FLAGS).unwrap_err();
        assert_eq!(error, ArgumentError::NotText);
        assert!(options.has("json"));
    }

    #[test]
    fn help_is_aligned() {
        let text = describe(FLAGS, Language::Russian);
        assert!(
            text.contains("  --json                     ответ в JSON\n"),
            "{text}"
        );
        assert!(text.contains("  --expect <адрес=значение>  ожидание\n"));
    }
}
