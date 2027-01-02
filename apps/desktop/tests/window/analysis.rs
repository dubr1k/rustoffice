//! Запросы Power Query и модель данных в панели свойств: путь пользователя от
//! таблицы до отчёта и вопрос о доступе к файлу.

use std::fs;

use egui::Key;
use ro_calc::{Cell, CellKey, Value};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::Language;
use ro_stage::text;

use crate::desk::{COMMAND, Desk, folder, options};

/// Книга с таблицей «Продажи».
fn book(folder: &std::path::Path) -> std::path::PathBuf {
    let document = OpenDocument::blank(DocumentKind::Sheets, &options()).unwrap();
    let edits = serde_json::from_value(serde_json::json!([
        {"op":"set_cells","at":"A1","values":[
            ["Город","Сумма"],["Москва",10],["Казань",5],["Москва",7]
        ]},
        {"op":"create_table","at":"A1:B4","name":"Продажи","header":true},
    ]));
    let edits: Vec<ro_commands::Edit> = edits.unwrap();
    let label = ro_i18n::Phrase::new("Данные", "Data");
    let plan = ro_commands::plan(&document, &edits, label, Language::Russian);
    let mut document = document;
    plan.ok().unwrap().apply(&mut document).unwrap();
    let path = folder.join("Книга.xlsx");
    fs::write(&path, document.write().unwrap()).unwrap();
    path
}

fn sheets(desk: &Desk) -> &ro_sheets::Workbook {
    let OpenDocument::Sheets(opened) = desk.document() else {
        panic!("активен не Sheets");
    };
    opened.session.model()
}

/// Заменяет текст поля с подписью.
fn fill(desk: &mut Desk, label: &str, value: &str) {
    desk.focus(label);
    desk.press(Key::A, COMMAND);
    desk.send(text(value));
}

#[test]
fn a_table_becomes_a_query_a_model_and_a_report() {
    let root = folder("analysis");
    let path = book(&root);
    // Высокое окно: раздел целиком помещается без прокрутки.
    let mut desk = Desk::sized(1400.0, 2400.0, &root.join("state"), vec![path]);
    desk.wait("книга не открылась", |desk| {
        desk.sees("Запросы Power Query")
    });

    desk.choose("Запросы Power Query");
    desk.choose("Пустой");
    fill(&mut desk, "Имя запроса", "Итоги");
    fill(
        &mut desk,
        "Текст на языке M",
        "Table.Group(Excel.CurrentWorkbook(){[Name=\"Продажи\"]}[Content], {\"Город\"}, {{\"Всего\", each List.Sum([Сумма]), type number}})",
    );
    desk.choose("Показать результат");
    desk.wait("нет ответа", |desk| desk.sees("Строк: 2"));
    assert!(desk.sees("Всего") && desk.sees("17"));
    // Предпросмотр книгу не меняет.
    assert!(sheets(&desk).sources.queries.is_empty());

    desk.choose("Загрузить на лист");
    desk.wait("нет таблицы", |desk| {
        sheets(desk).table("Итоги").is_some()
    });
    let model = sheets(&desk);
    assert_eq!(model.query("Итоги").unwrap().name, "Итоги");
    let sheet = model.table("Итоги").unwrap().table.sheet;
    let key = CellKey::new(sheet, Cell::new(1, 1));
    assert_eq!(model.book.view(key).value, Value::Number(17.0));
    desk.wait("кнопка не сменилась", |desk| {
        desk.sees("Обновить таблицу")
    });

    // Один шаг отмены убирает и лист, и запрос.
    desk.press(Key::Z, COMMAND);
    assert!(sheets(&desk).table("Итоги").is_none());
    assert!(sheets(&desk).sources.queries.is_empty());
}

/// Запрос собирается кнопками: текст на языке M пользователь не пишет.
#[test]
fn a_query_is_built_without_code() {
    let root = folder("analysis-steps");
    let path = book(&root);
    let mut desk = Desk::sized(1400.0, 2400.0, &root.join("state"), vec![path]);
    desk.wait("книга не открылась", |desk| {
        desk.sees("Запросы Power Query")
    });
    desk.choose("Запросы Power Query");
    desk.choose("Из таблицы");
    desk.choose("Продажи");
    desk.choose("Показать результат");
    desk.wait("нет ответа", |desk| desk.sees("Строк: 3"));

    desk.open_list("Столбец шага");
    desk.choose("Сумма");
    desk.open_list("Условие");
    desk.choose("больше или равно");
    fill(&mut desk, "Значение", "5,5");
    desk.choose("Добавить шаг");
    desk.wait("строки не отобраны", |desk| {
        desk.sees("Строк: 2")
    });

    desk.open_list("Новый шаг");
    desk.choose("Сгруппировать");
    desk.choose("Город");
    desk.open_list("Столбец шага");
    desk.choose("Сумма");
    fill(&mut desk, "Имя итога", "Всего");
    desk.choose("Добавить шаг");
    desk.wait("группы не посчитаны", |desk| {
        desk.sees("Строк: 1") && desk.sees("17")
    });

    // Шаг в середине: без отбора группировка видит все строки.
    desk.choose("Строки с примененным фильтром");
    desk.wait("шаг не показан", |desk| desk.sees("Строк: 2"));
    desk.choose("Убрать этот шаг");
    desk.wait(
        "группировка не пересчитана",
        |desk| desk.sees("Строк: 2") && desk.sees("Казань") && desk.sees("17"),
    );
    desk.choose("Убрать последний шаг");
    desk.wait("шаг не снят", |desk| desk.sees("Строк: 3"));
    desk.open_list("Новый шаг");
    desk.choose("Отобрать строки");
    desk.open_list("Столбец шага");
    desk.choose("Сумма");
    fill(&mut desk, "Значение", "5,5");
    desk.choose("Добавить шаг");
    desk.wait("строки не отобраны снова", |desk| {
        desk.sees("Строк: 2")
    });
    desk.choose("Загрузить на лист");
    desk.wait("нет таблицы", |desk| {
        sheets(desk).sources.queries.len() == 1
    });
    let text = &sheets(&desk).sources.queries[0].text;
    assert!(
        text.contains("each [Сумма] <> null and [Сумма] >= 5.5"),
        "{text}"
    );
}

#[test]
fn a_mistake_is_explained_and_a_file_needs_consent() {
    let root = folder("analysis-access");
    let path = book(&root);
    let data = root.join("курсы.csv");
    fs::write(&data, "Валюта;Курс\nUSD;80\nEUR;90\n").unwrap();
    let mut desk = Desk::sized(1400.0, 2400.0, &root.join("state"), vec![path]);
    desk.wait("книга не открылась", |desk| {
        desk.sees("Запросы Power Query")
    });
    desk.choose("Запросы Power Query");
    desk.choose("Пустой");
    fill(&mut desk, "Текст на языке M", "Table.Nope(1)");
    desk.choose("Показать результат");
    desk.wait("нет объяснения", |desk| {
        desk.stage.text().contains("Table.Nope не поддерживается")
    });

    let query = format!(
        "Table.PromoteHeaders(Csv.Document(File.Contents(\"{}\"), [Delimiter=\";\"]))",
        data.display()
    );
    fill(&mut desk, "Текст на языке M", &query);
    desk.choose("Показать результат");
    desk.wait("нет вопроса", |desk| {
        desk.sees("Разрешить и повторить")
    });
    assert!(!desk.sees("EUR"));
    desk.choose("Разрешить и повторить");
    desk.wait("файл не прочитан", |desk| desk.sees("EUR"));

    // Запрос к сайту собирается по адресу и тоже ждёт согласия.
    desk.choose("Из интернета…");
    fill(
        &mut desk,
        "Адрес в интернете",
        "http://127.0.0.1:9/rates.csv",
    );
    desk.choose("Создать запрос к сайту");
    desk.choose("Показать результат");
    desk.wait("нет вопроса о сайте", |desk| {
        desk.sees("Запрос хочет обратиться к http://127.0.0.1:9")
    });
    assert!(desk.sees("Csv.Document(Web.Contents("));
}

#[test]
fn a_measure_builds_a_report() {
    let root = folder("analysis-model");
    let path = book(&root);
    let mut desk = Desk::sized(1400.0, 2400.0, &root.join("state"), vec![path]);
    desk.wait("книга не открылась", |desk| {
        desk.sees("Модель данных")
    });
    desk.choose("Модель данных");
    desk.choose("Добавить таблицу");
    desk.choose("Продажи");
    desk.wait("таблица не добавлена", |desk| {
        !sheets(desk).data_model().tables.is_empty()
    });
    desk.choose("Меры");
    fill(&mut desk, "Имя меры", "Итого");
    fill(&mut desk, "Формула DAX", "SUM(Продажи[Сумма])");
    desk.choose("Посчитать");
    desk.wait("мера не посчитана", |desk| desk.sees("22"));
    desk.choose("Сохранить меру");
    desk.wait("мера не сохранена", |desk| {
        sheets(desk).data_model().measure("Итого").is_some()
    });
    desk.choose("Отчёт");
    fill(&mut desk, "Строки", "Продажи[Город]");
    desk.choose("Построить отчёт");
    desk.wait("отчёта нет", |desk| {
        sheets(desk).layouts.len() == 2
    });
    let model = sheets(&desk);
    let sheet = model.layouts[1].id;
    let value = |row, column| {
        model
            .book
            .view(CellKey::new(sheet, Cell::new(row, column)))
            .value
    };
    assert_eq!(value(1, 0), Value::text("Казань"));
    assert_eq!(value(3, 1), Value::Number(22.0));

    // Меру изменили: отчёт обновляется на том же листе.
    fill(&mut desk, "Формула DAX", "SUM(Продажи[Сумма]) * 2");
    desk.choose("Сохранить меру");
    desk.choose("Обновить модель");
    desk.wait("отчёт не обновлён", |desk| {
        let model = sheets(desk);
        let key = CellKey::new(sheet, Cell::new(3, 1));
        model.book.view(key).value == Value::Number(44.0)
    });
    assert_eq!(sheets(&desk).layouts.len(), 2);

    desk.choose("Показатели KPI");
    fill(&mut desk, "Цель: число или формула DAX", "40");
    desk.choose("Сохранить показатель");
    desk.wait("показатель не сохранён", |desk| {
        sheets(desk).data_model().kpi("Итого").is_some()
    });
    desk.wait(
        "статуса нет среди полей отчёта",
        |desk| desk.sees("Итого Status"),
    );
}

/// Вычисляемое поле: ошибка объясняется и не стирает формулу, верная формула
/// сразу доступна в значениях.
#[test]
fn a_calculated_field_is_added_in_the_panel() {
    let root = folder("pivot-formula");
    let path = book(&root);
    let mut document = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    let edits: Vec<ro_commands::Edit> = serde_json::from_value(serde_json::json!([
        {"op":"create_pivot","at":"Продажи","to":"E3","rows":["Город"],"values":[{"field":"Сумма"}]},
    ]))
    .unwrap();
    let label = ro_i18n::Phrase::new("Сводная", "Pivot");
    let plan = ro_commands::plan(&document, &edits, label, Language::Russian);
    plan.ok().unwrap().apply(&mut document).unwrap();
    fs::write(&path, document.write().unwrap()).unwrap();

    let mut desk = Desk::sized(1400.0, 2400.0, &root.join("state"), vec![path]);
    desk.wait("книга не открылась", |desk| {
        desk.sees("Модель данных")
    });
    fill(&mut desk, "Адрес ячейки", "E4");
    desk.press(Key::Enter, egui::Modifiers::NONE);
    desk.wait("панели нет", |desk| desk.sees("Имя сводной"));
    desk.choose("Вычисляемые поля");
    fill(&mut desk, "Имя поля", "Налог");
    fill(&mut desk, "Формула поля", "=ОКРУГЛ(Суммы*0,2;0)");
    desk.choose("Сохранить поле");
    desk.wait("нет объяснения", |desk| {
        desk.stage.text().contains("формула поля не разобрана")
    });
    fill(&mut desk, "Формула поля", "=ОКРУГЛ(Сумма*0,2;0)");
    desk.choose("Сохранить поле");
    desk.choose("Добавить в значения: Налог");
    let own = sheets(&desk).pivots().next().unwrap().1;
    assert_eq!(own.values.len(), 2);
    let end = CellKey::new(sheets(&desk).first_sheet().unwrap(), own.range.end);
    assert_eq!(sheets(&desk).book.view(end).value, Value::Number(4.0));
}

/// Сводная по модели: поля и меры расставляются в панели, итоги считает мера.
#[test]
fn a_pivot_table_is_built_from_the_model() {
    let root = folder("analysis-pivot");
    let path = book(&root);
    let mut desk = Desk::sized(1400.0, 2400.0, &root.join("state"), vec![path]);
    desk.wait("книга не открылась", |desk| {
        desk.sees("Модель данных")
    });
    desk.choose("Модель данных");
    desk.choose("Добавить таблицу");
    desk.choose("Продажи");
    desk.wait("таблица не добавлена", |desk| {
        !sheets(desk).data_model().tables.is_empty()
    });
    desk.choose("Меры");
    fill(&mut desk, "Имя меры", "Средний чек");
    fill(&mut desk, "Формула DAX", "AVERAGE(Продажи[Сумма])");
    desk.choose("Сохранить меру");
    desk.wait("мера не сохранена", |desk| {
        sheets(desk).data_model().measure("Средний чек").is_some()
    });
    desk.choose("Сводная по модели");
    desk.wait("сводной нет", |desk| {
        sheets(desk).pivots().count() == 1
    });
    let pivot = |desk: &Desk| sheets(desk).pivots().next().unwrap().1.clone();
    desk.wait("панели нет", |desk| desk.sees("Имя сводной"));
    desk.open_list("Город");
    desk.choose("Строки");
    desk.wait("поле не встало", |desk| {
        pivot(desk).rows.len() == 1
    });
    desk.choose("Добавить в значения: Средний чек");
    desk.wait("мера не встала", |desk| {
        pivot(desk).values.len() == 1
    });
    let own = pivot(&desk);
    assert_eq!(own.values[0].name, "Средний чек");
    let sheet = sheets(&desk).pivots().next().unwrap().0;
    let value = |row| {
        let key = CellKey::new(sheet, Cell::new(own.range.start.row + row, 1));
        sheets(&desk).book.view(key).value
    };
    assert_eq!(value(2), Value::Number(8.5));
    let Value::Number(total) = value(3) else {
        panic!("нет общего итога");
    };
    assert!((total - 22.0 / 3.0).abs() < 1e-12);
}

/// Создаёт запрос к базе и доходит до вопроса о доступе.
fn ask_for_a_base(desk: &mut Desk, server: &str) {
    desk.wait("книга не открылась", |desk| {
        desk.sees("Запросы Power Query")
    });
    desk.choose("Запросы Power Query");
    desk.choose("PostgreSQL…");
    fill(desk, "Сервер PostgreSQL", server);
    fill(desk, "База данных", "test");
    desk.choose("Создать запрос к базе");
}

fn log_in(desk: &mut Desk, password: &str) {
    desk.wait("нет вопроса о базе", |desk| {
        desk.sees("Подключиться и повторить")
    });
    fill(desk, "Пользователь базы", "reader");
    fill(desk, "Пароль базы", password);
    desk.choose("Подключиться и повторить");
}

#[test]
fn a_database_needs_a_login_and_an_answer() {
    let root = folder("analysis-database");
    let path = book(&root);
    let mut desk = Desk::sized(1400.0, 2400.0, &root.join("state"), vec![path]);
    // На первом порту никто не отвечает.
    ask_for_a_base(&mut desk, "127.0.0.1:1");
    desk.choose("Показать результат");
    log_in(&mut desk, "секрет");
    desk.wait("нет объяснения", |desk| {
        desk.stage.text().contains("сервер не отвечает")
    });
    assert!(!desk.stage.text().contains("секрет"));
}

/// Сервер готовит `crates/services/postgres/tests/server.sql`.
#[test]
#[ignore = "нужен сервер PostgreSQL"]
fn a_database_table_is_loaded_to_a_sheet() {
    let server = std::env::var("RUSTOFFICE_TEST_POSTGRES").expect("адрес сервера");
    let root = folder("analysis-database-live");
    let path = book(&root);
    let mut desk = Desk::sized(1400.0, 2400.0, &root.join("state"), vec![path]);
    ask_for_a_base(&mut desk, &server);
    desk.choose("Показать результат");
    log_in(&mut desk, "другой");
    desk.wait("отказ не показан", |desk| {
        desk.stage.text().contains("не принял имя или пароль")
    });
    log_in(&mut desk, "пароль 1");
    desk.wait("нет списка таблиц", |desk| {
        desk.sees("totals")
    });

    assert!(!desk.stage.text().contains("Ячеек с ошибками"));
    desk.choose("Открыть таблицу");
    desk.choose("public.sales");
    desk.wait("таблица не открылась", |desk| {
        desk.sees("Кофе")
    });
    desk.choose("Загрузить на лист");
    desk.wait("таблица не загружена", |desk| {
        sheets(desk).table("sales").is_some()
    });
    let model = sheets(&desk);
    let sheet = model.table("sales").unwrap().table.sheet;
    let value = |row, column| {
        model
            .book
            .view(CellKey::new(sheet, Cell::new(row, column)))
            .value
    };
    assert_eq!(value(1, 1), Value::text("Чай"));
    assert_eq!(value(1, 2), Value::Number(10.5));
    assert_eq!(value(1, 3), Value::Number(46_023.0));
}
