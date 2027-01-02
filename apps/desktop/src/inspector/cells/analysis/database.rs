//! Базы данных запроса: вход, вопрос пользователю и перевод ответа.
//!
//! Имя и пароль живут, пока открыта книга: в файл, настройки и журнал они не
//! попадают.

use std::sync::{Arc, Mutex, PoisonError};

use egui::{Button, RichText, TextEdit, Ui};
use ro_i18n::{Language, tr};
use ro_mashup::{
    Base, DatabaseRequest, Fault, Kind, Names, TICKS_PER_DAY, Table, Value, day_number,
};
use ro_postgres::{Answer, Datum, Day, Failure, Limits, Login};
use ro_sheets::QueryGrid;
use ro_view_kit::Kit;

const PORT: u16 = 5_432;

/// Почему прежний вход не удался.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Trouble {
    Refused(String),
    /// Сервер не шифрует соединение.
    Plain,
}

/// База, к которой запрос хочет подключиться.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Place {
    host: String,
    port: u16,
    database: String,
    trouble: Option<Trouble>,
}

impl Place {
    /// Узел из `PostgreSQL.Database`: имя или адрес, можно с портом.
    fn read(server: &str, database: &str) -> Option<Self> {
        let (host, port) = match server.strip_prefix('[') {
            Some(rest) => {
                let (host, rest) = rest.split_once(']')?;
                (host, rest.strip_prefix(':'))
            }
            None if server.matches(':').count() > 1 => (server, None),
            None => match server.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (server, None),
            },
        };
        let is_known = |own: char| own.is_alphanumeric() || matches!(own, '.' | '-' | '_' | ':');
        if host.is_empty() || !host.chars().all(is_known) || database.is_empty() {
            return None;
        }
        Some(Self {
            host: host.to_lowercase(),
            port: port.map_or(Some(PORT), |own| own.parse().ok())?,
            database: database.to_owned(),
            trouble: None,
        })
    }

    fn fits(&self, login: &Login) -> bool {
        (&self.host, self.port, &self.database) == (&login.host, login.port, &login.database)
    }

    pub fn question(&self, language: Language) -> String {
        let Self {
            host,
            port,
            database,
            ..
        } = self;
        tr!(
            language,
            "Запрос хочет прочитать базу {database} на сервере {host}:{port}. Данные базы меняться не будут.",
            "The query wants to read the database {database} on the server {host}:{port}. The database will not be changed."
        )
    }
}

/// Ответы одного расчёта: таблицу модели и отчёта не читаем дважды.
type Known = Mutex<Vec<(DatabaseRequest, Table)>>;

#[derive(Default)]
pub(super) struct Bases {
    pub logins: Vec<Login>,
    known: Known,
}

impl Bases {
    pub fn new(logins: Vec<Login>) -> Self {
        Self {
            logins,
            known: Known::default(),
        }
    }

    /// `Err(Ok(…))` — нужно спросить пользователя.
    pub fn read(
        &self,
        request: &DatabaseRequest,
        stop: &dyn Fn() -> bool,
    ) -> Result<Table, Result<Place, Fault>> {
        let place = Place::read(&request.server, &request.database).ok_or_else(|| {
            Err(Fault::source(
                "сервер записан неверно, нужно имя или имя:порт",
                "the server is not valid, use a name or name:port",
            ))
        })?;
        let Some(login) = self.logins.iter().find(|own| place.fits(own)) else {
            return Err(Ok(place));
        };
        let known = || self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, table)) = known().iter().find(|(own, _)| own == request) {
            return Ok(table.clone());
        }
        let limits = Limits {
            seconds: request.seconds.unwrap_or(Limits::default().seconds),
            ..Limits::default()
        };
        let answer = ro_postgres::read(login, &request.text, limits, stop);
        let answer = answer.map_err(|failure| match failure {
            Failure::Refused(text) => Ok(Place {
                trouble: Some(Trouble::Refused(text)),
                ..place.clone()
            }),
            Failure::Plain => Ok(Place {
                trouble: Some(Trouble::Plain),
                ..place.clone()
            }),
            other => Err(explained(&other)),
        })?;
        let table = table(answer).map_err(Err)?;
        known().push((request.clone(), table.clone()));
        Ok(table)
    }
}

fn explained(failure: &Failure) -> Fault {
    let (russian, english) = match failure {
        Failure::Encryption(text) => (
            format!("не удалось проверить сертификат сервера: {text}"),
            format!("the server certificate could not be verified: {text}"),
        ),
        Failure::Network(text) => (
            format!("сервер не отвечает: {text}"),
            format!("the server does not respond: {text}"),
        ),
        Failure::Server(code, text) => (
            format!("сервер отклонил запрос ({code}): {text}"),
            format!("the server rejected the query ({code}): {text}"),
        ),
        Failure::NotSelect => (
            "из базы можно только читать: начните запрос с SELECT или WITH".to_owned(),
            "a database is read only: start the query with SELECT or WITH".to_owned(),
        ),
        Failure::TooLarge => (
            "ответ базы больше 256 МиБ, отберите строки запросом SQL в параметре Query".to_owned(),
            "the database answer exceeds 256 MiB, filter the rows with SQL in the Query option"
                .to_owned(),
        ),
        Failure::Stopped => (
            "расчёт отменён".to_owned(),
            "the evaluation was cancelled".to_owned(),
        ),
        _ => (
            "сервер ответил непонятно, это PostgreSQL?".to_owned(),
            "the server answer is not understood, is it PostgreSQL?".to_owned(),
        ),
    };
    Fault::source(russian, english)
}

fn table(answer: Answer) -> Result<Table, Fault> {
    let kinds = answer.columns.iter().map(|own| {
        Kind::new(match own.kind {
            ro_postgres::Kind::Logical => Base::Logical,
            ro_postgres::Kind::Integer => Base::Integer,
            ro_postgres::Kind::Number => Base::Number,
            ro_postgres::Kind::Text => Base::Text,
            ro_postgres::Kind::Date => Base::Date,
            ro_postgres::Kind::Time => Base::Time,
            ro_postgres::Kind::Moment => Base::DateTime,
            ro_postgres::Kind::Instant => Base::DateTimeZone,
            ro_postgres::Kind::Bytes => Base::Binary,
        })
        .nullable()
    });
    // В запросе SQL имена столбцов могут повторяться: `SELECT a.id, b.id`.
    let mut names: Vec<Arc<str>> = Vec::with_capacity(answer.columns.len());
    for column in &answer.columns {
        let mut name: Arc<str> = column.name.as_str().into();
        let mut number = 1;
        while names.contains(&name) {
            name = format!("{}.{number}", column.name).into();
            number += 1;
        }
        names.push(name);
    }
    let kinds = kinds.collect();
    let rows = answer
        .rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .zip(&answer.columns)
                .map(|(own, column)| Ok(own.map_or(Value::Null, |own| value(own, column.kind))))
                .collect()
        })
        .collect();
    Ok(Table::typed(Names::new(names)?, kinds, rows))
}

fn value(datum: Datum, kind: ro_postgres::Kind) -> Value {
    let number = |own: Day| day_number(own.year, own.month, own.day);
    match datum {
        Datum::Logical(own) => Value::Logical(own),
        Datum::Number(own) => Value::Number(own),
        Datum::Text(own) => Value::text(own),
        Datum::Date(own) => number(own).map_or(Value::Null, Value::Date),
        Datum::Time(own) => Value::Time(own),
        Datum::Moment(own, ticks) => number(own).map_or(Value::Null, |day| {
            let ticks = i64::from(day) * TICKS_PER_DAY + ticks;
            if kind == ro_postgres::Kind::Instant {
                Value::DateTimeZone(ticks, 0)
            } else {
                Value::DateTime(ticks)
            }
        }),
        Datum::Bytes(own) => Value::Binary(own.into()),
    }
}

/// Имя и пароль, которые сейчас вводят.
#[derive(Default)]
pub(super) struct Entry {
    user: String,
    password: String,
    allows_plain: bool,
}

/// Поля входа под вопросом о базе. Возвращает готовый вход.
pub(super) fn ask(ui: &mut Ui, kit: &Kit, place: &Place, entry: &mut Entry) -> Option<Login> {
    let language = kit.language;
    ui.label(place.question(language));
    match &place.trouble {
        Some(Trouble::Refused(text)) => {
            let text = tr!(
                language,
                "Сервер не принял имя или пароль: {text}",
                "The server did not accept the name or password: {text}"
            );
            ui.label(RichText::new(text).color(kit.colors.error));
        }
        Some(Trouble::Plain) => {
            let text = language.pick(
                "Сервер не шифрует соединение. Данные сможет увидеть любой в той же сети.",
                "The server does not encrypt the connection. Anyone on the same network can see the data.",
            );
            ui.label(RichText::new(text).color(kit.colors.error));
            ui.checkbox(
                &mut entry.allows_plain,
                language.pick("Подключиться без шифрования", "Connect without encryption"),
            );
        }
        None => {}
    }
    let mut line = |title: &str, value: &mut String, is_secret: bool| {
        let label = ui.label(title);
        ui.add(
            TextEdit::singleline(value)
                .password(is_secret)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label.id);
    };
    line(
        language.pick("Пользователь базы", "Database user"),
        &mut entry.user,
        false,
    );
    line(
        language.pick("Пароль базы", "Database password"),
        &mut entry.password,
        true,
    );
    ui.small(language.pick(
        "Пароль хранится до закрытия книги и в файл не записывается.",
        "The password is kept until the workbook is closed and is not saved to the file.",
    ));
    let is_ready = !entry.user.trim().is_empty()
        && (place.trouble != Some(Trouble::Plain) || entry.allows_plain);
    let title = language.pick("Подключиться и повторить", "Connect and repeat");
    ui.add_enabled(is_ready, Button::new(title))
        .clicked()
        .then(|| Login {
            host: place.host.clone(),
            port: place.port,
            database: place.database.clone(),
            user: entry.user.trim().to_owned(),
            password: std::mem::take(&mut entry.password),
            allows_plain: std::mem::take(&mut entry.allows_plain),
        })
}

/// Таблицы из списка, который вернула `PostgreSQL.Database`.
pub(super) fn tables_in(grid: &QueryGrid) -> Vec<(String, String)> {
    if grid.columns != ["Name", "Data", "Schema", "Item", "Kind"] {
        return Vec::new();
    }
    let text = |value: &ro_calc::Value| match value {
        ro_calc::Value::Text(text) => Some(text.to_string()),
        _ => None,
    };
    grid.rows
        .iter()
        .filter_map(|row| Some((text(&row[2].0)?, text(&row[3].0)?)))
        .collect()
}

/// Кнопка со списком таблиц над ответом.
pub(super) fn choose(
    ui: &mut Ui,
    language: Language,
    tables: &[(String, String)],
) -> Option<(String, String)> {
    if tables.is_empty() {
        return None;
    }
    let mut chosen = None;
    ui.menu_button(
        language.pick("Открыть таблицу", "Open a table"),
        |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for own in tables {
                        if ui.button(format!("{}.{}", own.0, own.1)).clicked() {
                            chosen = Some(own.clone());
                            ui.close();
                        }
                    }
                });
        },
    );
    chosen
}

/// Запрос с добавленным шагом выбора таблицы. Если конец запроса — имя шага,
/// новый шаг встаёт следом, иначе прежний текст становится первым шагом.
pub(super) fn with_table(text: &str, schema: &str, item: &str, language: Language) -> String {
    let quoted = |own: &str| own.replace('"', "\"\"");
    let (base, table) = language.pick(("База", "Таблица"), ("Base", "Table"));
    let pick = format!(
        "{{[Schema=\"{}\", Item=\"{}\"]}}[Data]",
        quoted(schema),
        quoted(item)
    );
    let steps = ro_mashup::Document::steps(text).unwrap_or_default();
    if let Some((head, last)) = text.trim_end().rsplit_once("\nin\n")
        && steps.iter().any(|own| own == last.trim())
        && !steps.iter().any(|own| own == table)
    {
        let last = last.trim();
        return format!("{head},\n    {table} = {last}{pick}\nin\n    {table}");
    }
    format!("let\n    {base} = {text},\n    {table} = {base}{pick}\nin\n    {table}")
}

/// Сервер и база нового запроса.
#[derive(Default)]
pub(super) struct Source {
    pub is_open: bool,
    server: String,
    database: String,
}

impl Source {
    /// Поля нового запроса. Возвращает его имя и текст.
    pub fn show(&mut self, ui: &mut Ui, language: Language) -> Option<(String, String)> {
        for (title, value, hint) in [
            (
                language.pick("Сервер PostgreSQL", "PostgreSQL server"),
                &mut self.server,
                "db.example.org:5432",
            ),
            (
                language.pick("База данных", "Database"),
                &mut self.database,
                "",
            ),
        ] {
            let label = ui.label(title);
            ui.add(
                TextEdit::singleline(value)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id);
        }
        let place = Place::read(self.server.trim(), self.database.trim());
        let title = language.pick("Создать запрос к базе", "Create a database query");
        let is_made = ui
            .add_enabled(place.is_some(), Button::new(title))
            .clicked();
        is_made.then(|| {
            let quoted = |own: &str| own.trim().replace('"', "\"\"");
            let source = language.pick("Источник", "Source");
            let text = format!(
                "let\n    {source} = PostgreSQL.Database(\"{}\", \"{}\")\nin\n    {source}",
                quoted(&self.server),
                quoted(&self.database)
            );
            let name = self.database.trim().replace(['"', '.'], "_");
            self.is_open = false;
            (name, text)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_read_with_and_without_a_port() {
        let place = |server: &str| {
            let own = Place::read(server, "shop")?;
            Some((own.host, own.port))
        };
        assert_eq!(place("DB.local"), Some(("db.local".to_owned(), 5_432)));
        assert_eq!(place("db:5433"), Some(("db".to_owned(), 5_433)));
        assert_eq!(place("[::1]:5433"), Some(("::1".to_owned(), 5_433)));
        assert_eq!(place("::1"), Some(("::1".to_owned(), 5_432)));
        for wrong in ["", "db:x", "user@db", "db/shop", "db?ssl=off", "[::1"] {
            assert_eq!(place(wrong), None, "{wrong}");
        }
        assert!(Place::read("db", "").is_none());
    }

    #[test]
    fn answers_become_typed_tables() {
        let column = |name: &str, kind| ro_postgres::Column {
            name: name.to_owned(),
            kind,
        };
        let day = Day {
            year: 2026,
            month: 1,
            day: 2,
        };
        let own = table(Answer {
            columns: vec![
                column("id", ro_postgres::Kind::Integer),
                column("id", ro_postgres::Kind::Instant),
            ],
            rows: vec![
                vec![Some(Datum::Number(1.0)), Some(Datum::Moment(day, 5))],
                vec![None, None],
            ],
        })
        .expect("таблица");
        let names: Vec<&str> = own.names.list().iter().map(|own| &**own).collect();
        assert_eq!(names, ["id", "id.1"]);
        assert_eq!(own.kinds[0].base, Base::Integer);
        let Ok(Value::DateTimeZone(ticks, 0)) = own.rows[0][1] else {
            panic!("{:?}", own.rows[0]);
        };
        assert_eq!(ticks % TICKS_PER_DAY, 5);
        assert!(matches!(own.rows[1][0], Ok(Value::Null)));
    }

    #[test]
    fn a_chosen_table_becomes_the_next_step() {
        let text = "let\n    Source = PostgreSQL.Database(\"db\", \"shop\")\nin\n    Source";
        let first = with_table(text, "public", "a \"b\"", Language::English);
        assert_eq!(
            first,
            "let\n    Source = PostgreSQL.Database(\"db\", \"shop\"),\n    \
             Table = Source{[Schema=\"public\", Item=\"a \"\"b\"\"\"]}[Data]\nin\n    Table"
        );
        let steps = ro_mashup::Document::steps(&first).expect("текст разбирается");
        assert_eq!(steps, ["Source", "Table"]);
        for text in ["PostgreSQL.Database(\"db\", \"shop\")", &first] {
            let next = with_table(text, "s", "t", Language::English);
            let steps = ro_mashup::Document::steps(&next).expect("текст разбирается");
            assert_eq!(steps, ["Base", "Table"]);
        }
    }

    #[test]
    fn an_unknown_base_asks_before_any_connection() {
        let bases = Bases::default();
        let request = DatabaseRequest {
            server: "db.invalid".to_owned(),
            database: "shop".to_owned(),
            text: "SELECT 1".to_owned(),
            seconds: None,
        };
        let asked = bases.read(&request, &|| false);
        assert!(matches!(asked, Err(Ok(place)) if place.host == "db.invalid"));
    }
}
