//! Слова, которые LaTeX печатает сам: их язык задаёт `babel` или `polyglossia`.

/// Язык документа.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tongue {
    #[default]
    English,
    Russian,
    Ukrainian,
    German,
    French,
    Spanish,
}

impl Tongue {
    pub fn of(name: &str) -> Option<Self> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "english" | "american" | "british" | "usenglish" | "ukenglish" | "en" => Self::English,
            "russian" | "ru" => Self::Russian,
            "ukrainian" | "uk" => Self::Ukrainian,
            "german" | "ngerman" | "austrian" | "naustrian" | "de" => Self::German,
            "french" | "francais" | "fr" => Self::French,
            "spanish" | "es" => Self::Spanish,
            _ => return None,
        })
    }

    /// Метка языка для проверки правописания.
    pub fn tag(self) -> &'static str {
        match self {
            Self::English => "en-US",
            Self::Russian => "ru-RU",
            Self::Ukrainian => "uk-UA",
            Self::German => "de-DE",
            Self::French => "fr-FR",
            Self::Spanish => "es-ES",
        }
    }

    pub fn quotes(self) -> (&'static str, &'static str) {
        match self {
            Self::English => ("“", "”"),
            Self::German => ("„", "“"),
            Self::Russian | Self::Ukrainian | Self::Spanish => ("«", "»"),
            Self::French => ("«\u{A0}", "\u{A0}»"),
        }
    }

    pub fn word(self, name: &str) -> Option<&'static str> {
        // Английский, русский, украинский, немецкий, французский, испанский.
        let all: [&'static str; 6] = match name {
            "contentsname" => [
                "Contents",
                "Содержание",
                "Зміст",
                "Inhaltsverzeichnis",
                "Table des matières",
                "Índice",
            ],
            "listfigurename" => [
                "List of Figures",
                "Список иллюстраций",
                "Перелік ілюстрацій",
                "Abbildungsverzeichnis",
                "Table des figures",
                "Índice de figuras",
            ],
            "listtablename" => [
                "List of Tables",
                "Список таблиц",
                "Перелік таблиць",
                "Tabellenverzeichnis",
                "Liste des tableaux",
                "Índice de cuadros",
            ],
            "refname" => [
                "References",
                "Список литературы",
                "Література",
                "Literatur",
                "Références",
                "Referencias",
            ],
            "bibname" => [
                "Bibliography",
                "Литература",
                "Бібліографія",
                "Literaturverzeichnis",
                "Bibliographie",
                "Bibliografía",
            ],
            "indexname" => [
                "Index",
                "Предметный указатель",
                "Предметний покажчик",
                "Index",
                "Index",
                "Índice alfabético",
            ],
            "figurename" => ["Figure", "Рис.", "Рис.", "Abbildung", "Figure", "Figura"],
            "tablename" => ["Table", "Таблица", "Таблиця", "Tabelle", "Table", "Cuadro"],
            "lstlistingname" => [
                "Listing",
                "Листинг",
                "Лістинг",
                "Listing",
                "Listing",
                "Listado",
            ],
            "algorithmname" => [
                "Algorithm",
                "Алгоритм",
                "Алгоритм",
                "Algorithmus",
                "Algorithme",
                "Algoritmo",
            ],
            "listofalgorithms" => [
                "List of Algorithms",
                "Список алгоритмов",
                "Перелік алгоритмів",
                "Algorithmenverzeichnis",
                "Liste des algorithmes",
                "Índice de algoritmos",
            ],
            "lstlistoflistings" => [
                "Listings",
                "Список листингов",
                "Перелік лістингів",
                "Listings",
                "Listings",
                "Listados",
            ],
            "partname" => ["Part", "Часть", "Частина", "Teil", "Partie", "Parte"],
            "chaptername" => [
                "Chapter",
                "Глава",
                "Розділ",
                "Kapitel",
                "Chapitre",
                "Capítulo",
            ],
            "appendixname" => [
                "Appendix",
                "Приложение",
                "Додаток",
                "Anhang",
                "Annexe",
                "Apéndice",
            ],
            "abstractname" => [
                "Abstract",
                "Аннотация",
                "Анотація",
                "Zusammenfassung",
                "Résumé",
                "Resumen",
            ],
            "proofname" => [
                "Proof",
                "Доказательство",
                "Доведення",
                "Beweis",
                "Démonstration",
                "Demostración",
            ],
            "pagename" => ["Page", "Стр.", "Стор.", "Seite", "Page", "Página"],
            _ => return None,
        };
        Some(all[self as usize])
    }

    /// Чем названа ссылка `\autoref` и `\cref`: по имени счётчика.
    pub fn reference(self, counter: &str) -> Option<&'static str> {
        let all: [&'static str; 6] = match counter {
            "section" | "subsection" | "subsubsection" => [
                "section",
                "раздел",
                "розділ",
                "Abschnitt",
                "section",
                "sección",
            ],
            "chapter" => [
                "chapter",
                "глава",
                "розділ",
                "Kapitel",
                "chapitre",
                "capítulo",
            ],
            "part" => ["part", "часть", "частина", "Teil", "partie", "parte"],
            "equation" => [
                "equation",
                "уравнение",
                "рівняння",
                "Gleichung",
                "équation",
                "ecuación",
            ],
            "figure" => ["figure", "рис.", "рис.", "Abbildung", "figure", "figura"],
            "table" => [
                "table",
                "таблица",
                "таблиця",
                "Tabelle",
                "tableau",
                "cuadro",
            ],
            "enumi" | "enumii" | "enumiii" | "enumiv" => {
                ["item", "пункт", "пункт", "Punkt", "point", "punto"]
            }
            "footnote" => ["footnote", "сноска", "виноска", "Fußnote", "note", "nota"],
            _ => return None,
        };
        Some(all[self as usize])
    }

    /// Дата `\today`: год, месяц и день.
    pub fn date(self, (year, month, day): (i32, u8, u8)) -> String {
        let months: [&str; 12] = match self {
            Self::English => [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ],
            Self::Russian => [
                "января",
                "февраля",
                "марта",
                "апреля",
                "мая",
                "июня",
                "июля",
                "августа",
                "сентября",
                "октября",
                "ноября",
                "декабря",
            ],
            Self::Ukrainian => [
                "січня",
                "лютого",
                "березня",
                "квітня",
                "травня",
                "червня",
                "липня",
                "серпня",
                "вересня",
                "жовтня",
                "листопада",
                "грудня",
            ],
            Self::German => [
                "Januar",
                "Februar",
                "März",
                "April",
                "Mai",
                "Juni",
                "Juli",
                "August",
                "September",
                "Oktober",
                "November",
                "Dezember",
            ],
            Self::French => [
                "janvier",
                "février",
                "mars",
                "avril",
                "mai",
                "juin",
                "juillet",
                "août",
                "septembre",
                "octobre",
                "novembre",
                "décembre",
            ],
            Self::Spanish => [
                "enero",
                "febrero",
                "marzo",
                "abril",
                "mayo",
                "junio",
                "julio",
                "agosto",
                "septiembre",
                "octubre",
                "noviembre",
                "diciembre",
            ],
        };
        let name = months[usize::from(month.clamp(1, 12)) - 1];
        match self {
            Self::English => format!("{name} {day}, {year}"),
            Self::Russian => format!("{day} {name} {year}\u{A0}г."),
            Self::Ukrainian => format!("{day} {name} {year}\u{A0}р."),
            Self::German => format!("{day}. {name} {year}"),
            Self::French => format!("{day} {name} {year}"),
            Self::Spanish => format!("{day} de {name} de {year}"),
        }
    }
}
