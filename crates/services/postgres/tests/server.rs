//! Проверка на настоящем сервере. Запускается вручную:
//!
//! `RUSTOFFICE_TEST_POSTGRES=127.0.0.1:5432 cargo test -p ro-postgres -- --ignored`
//!
//! Нужны база `test`, пользователь `reader` с паролем `пароль 1` и таблица из
//! `server.sql`. Имя узла с шифрованием передаётся в
//! `RUSTOFFICE_TEST_POSTGRES_TLS`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use ro_postgres::{Datum, Failure, Kind, Limits, Login, read};

fn login(variable: &str) -> Login {
    let address = std::env::var(variable).expect("адрес сервера");
    let (host, port) = address.rsplit_once(':').expect("узел:порт");
    Login {
        host: host.to_owned(),
        port: port.parse().expect("порт"),
        database: "test".to_owned(),
        user: "reader".to_owned(),
        password: "пароль 1".to_owned(),
        allows_plain: false,
    }
}

fn run(sql: &str) -> Result<ro_postgres::Answer, Failure> {
    let login = login("RUSTOFFICE_TEST_POSTGRES");
    read(&login, sql, Limits::default(), &|| false)
}

#[test]
#[ignore = "нужен сервер PostgreSQL"]
fn types_and_blanks_are_read() {
    let answer = run("SELECT * FROM sales ORDER BY id").expect("строки");
    let kinds: Vec<Kind> = answer.columns.iter().map(|own| own.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Integer,
            Kind::Text,
            Kind::Number,
            Kind::Date,
            Kind::Instant,
            Kind::Logical,
            Kind::Bytes
        ]
    );
    assert_eq!(answer.rows.len(), 3);
    assert_eq!(answer.rows[0][1], Some(Datum::Text("Чай".to_owned())));
    assert_eq!(answer.rows[0][2], Some(Datum::Number(10.5)));
    assert_eq!(answer.rows[2][1], None);
    // Московская полночь — это 21:00 предыдущего дня по UTC.
    let Some(Datum::Moment(day, ticks)) = &answer.rows[0][4] else {
        panic!("{:?}", answer.rows[0]);
    };
    assert_eq!((day.day, ticks / 36_000_000_000), (31, 21));
}

#[test]
#[ignore = "нужен сервер PostgreSQL"]
fn writing_is_impossible() {
    for sql in [
        "WITH a AS (INSERT INTO sales (id) VALUES (9) RETURNING id) SELECT * FROM a",
        "SELECT 1; DROP TABLE sales",
        "SELECT nextval('counter')",
        "SELECT set_config('transaction_read_only', 'off', true); DELETE FROM sales",
    ] {
        let found = run(sql);
        assert!(
            matches!(found, Err(Failure::Server(..))),
            "{sql}: {found:?}"
        );
    }
    assert_eq!(run("DELETE FROM sales"), Err(Failure::NotSelect));
    assert_eq!(run("TABLE sales").expect("таблица").rows.len(), 3);
}

#[test]
#[ignore = "нужен сервер PostgreSQL"]
fn a_wrong_password_and_query_are_explained() {
    let mut wrong = login("RUSTOFFICE_TEST_POSTGRES");
    wrong.password = "other".to_owned();
    let found = read(&wrong, "SELECT 1", Limits::default(), &|| false);
    assert!(matches!(found, Err(Failure::Refused(_))), "{found:?}");
    assert!(!format!("{wrong:?}").contains("other"));
    let found = run("SELECT nope FROM sales");
    let Err(Failure::Server(code, text)) = found else {
        panic!("{found:?}");
    };
    assert_eq!(code, "42703");
    assert!(text.contains("nope"));
}

#[test]
#[ignore = "нужен сервер PostgreSQL"]
fn long_answers_stop_by_size_time_and_request() {
    let login = login("RUSTOFFICE_TEST_POSTGRES");
    let many = "SELECT repeat('x', 100) FROM generate_series(1, 1000000)";
    let small = Limits {
        bytes: 1 << 20,
        seconds: 60,
    };
    assert_eq!(read(&login, many, small, &|| false), Err(Failure::TooLarge));
    let asked = AtomicUsize::new(0);
    let start = Instant::now();
    let stop = || asked.fetch_add(1, Ordering::Relaxed) > 20;
    let found = read(&login, "SELECT pg_sleep(30)", Limits::default(), &stop);
    assert_eq!(found, Err(Failure::Stopped));
    assert!(start.elapsed().as_secs() < 10);
    let short = Limits {
        seconds: 1,
        ..Limits::default()
    };
    let found = read(&login, "SELECT pg_sleep(30)", short, &|| false);
    assert!(
        matches!(found, Err(Failure::Server(..) | Failure::Network(_))),
        "{found:?}"
    );
    let start = Instant::now();
    let answer = run("SELECT g, g::text, g * 1.5 FROM generate_series(1, 500000) g");
    assert_eq!(answer.expect("строки").rows.len(), 500_000);
    println!("500 000 строк: {:?}", start.elapsed());
}

/// Сертификат сервера подписан своим центром. Если ему доверяют через
/// `SSL_CERT_FILE`, задайте и `RUSTOFFICE_TEST_POSTGRES_TRUST`.
#[test]
#[ignore = "нужен сервер PostgreSQL с шифрованием"]
fn encryption_checks_the_certificate() {
    let own = login("RUSTOFFICE_TEST_POSTGRES_TLS");
    let sql = "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()";
    let found = read(&own, sql, Limits::default(), &|| false);
    if std::env::var("RUSTOFFICE_TEST_POSTGRES_TRUST").is_ok() {
        let rows = found.expect("строки").rows;
        assert_eq!(rows, [[Some(Datum::Logical(true))]]);
        let other = Login {
            host: "127.0.0.1".to_owned(),
            ..own
        };
        let found = read(&other, sql, Limits::default(), &|| false);
        assert!(matches!(found, Err(Failure::Encryption(_))), "{found:?}");
    } else {
        assert!(matches!(found, Err(Failure::Encryption(_))), "{found:?}");
    }
}
