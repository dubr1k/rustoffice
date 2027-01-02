//! Шаги, которые добавляют кнопками: каждый даёт верный текст и верный ответ.

use ro_i18n::Language;
use ro_mashup::steps::{
    ColumnType, Join, Literal, Step, Test, Total, append, insert, remove, rename,
};
use ro_mashup::{Closed, Document, Value};

const TABLE: &str = r##"#table({"Город", "Товар №", "Сумма"}, {{"Омск", " чай ", 5}, {"Тверь", "кофе", 7}, {"Омск", "Чай", 1}, {null, null, null}})"##;
const PRICES: &str = r##"#table({"Имя", "Страна"}, {{"Омск", "Россия"}, {"Рим", "Италия"}})"##;

fn show(value: &Value) -> String {
    match value {
        Value::Null => "-".to_owned(),
        Value::Text(text) => text.to_string(),
        Value::Number(number) => number.to_string(),
        other => format!("{other:?}"),
    }
}

/// Строки ответа через запятую. Первая — заголовки.
fn run(text: &str) -> Vec<String> {
    let mut document = Document::new(Language::Russian);
    document.add("Ответ", text);
    document.add("Города и страны", PRICES);
    let value = document.evaluate("Ответ", &Closed, &|| false);
    let value = value
        .unwrap_or_else(|failure| panic!("{}\n{text}", failure.fault.message(Language::Russian)));
    let table = value.into_table();
    let names = table.names.list().iter().map(|own| own.to_string());
    let mut output = vec![names.collect::<Vec<_>>().join(",")];
    for row in table.rows.iter() {
        let cells = row.iter().map(|cell| match cell {
            Ok(value) => show(value),
            Err(_) => "!".to_owned(),
        });
        output.push(cells.collect::<Vec<_>>().join(","));
    }
    output
}

fn after(step: Step) -> Vec<String> {
    run(&append(TABLE, &step, Language::Russian).expect("шаг"))
}

fn own(text: &str) -> String {
    text.to_owned()
}

fn filter(column: &str, test: Test, value: Literal) -> Vec<String> {
    let step = Step::Filter {
        column: own(column),
        test,
        value,
    };
    after(step)[1..].to_vec()
}

#[test]
fn columns_are_chosen_renamed_and_retyped() {
    assert_eq!(
        after(Step::Keep(vec![own("Сумма")])),
        ["Сумма", "5", "7", "1", "-"]
    );
    assert_eq!(
        after(Step::Remove(vec![own("Товар №"), own("Сумма")]))[0],
        "Город"
    );
    let step = Step::Rename {
        column: own("Товар №"),
        name: own("Товар \"новый\""),
    };
    assert_eq!(after(step)[0], "Город,Товар \"новый\",Сумма");
    let step = Step::Type {
        column: own("Сумма"),
        kind: ColumnType::Text,
        culture: Some(own("ru-RU")),
    };
    let text = append(TABLE, &step, Language::Russian).unwrap();
    assert!(text.contains("type text}}, \"ru-RU\")"), "{text}");
    assert_eq!(run(&text)[1], "Омск, чай ,5");
    let step = Step::Custom {
        name: own("Двойная"),
        formula: own("= [Сумма] * 2"),
    };
    assert_eq!(after(step)[2], "Тверь,кофе,7,14");
    assert_eq!(after(Step::Index(own("№")))[3], "Омск,Чай,1,3");
}

#[test]
fn rows_are_filtered_without_surprises_from_blanks() {
    let text = |own: &str| Literal::Text(own.to_owned());
    assert_eq!(filter("Город", Test::Equal, text("Омск")).len(), 2);
    assert_eq!(filter("Город", Test::Different, text("Омск")).len(), 2);
    assert_eq!(
        filter("Сумма", Test::Greater, Literal::Number(4.5)).len(),
        2
    );
    assert_eq!(
        filter("Сумма", Test::LessOrEqual, Literal::Number(5.0)).len(),
        2
    );
    assert_eq!(filter("Товар №", Test::Contains, text("ЧАЙ")).len(), 2);
    assert_eq!(filter("Товар №", Test::Lacks, text("чай")).len(), 2);
    assert_eq!(filter("Товар №", Test::Begins, text("ча")).len(), 1);
    assert_eq!(filter("Товар №", Test::Ends, text("Е")).len(), 1);
    assert_eq!(filter("Город", Test::Blank, Literal::Null), ["-,-,-"]);
    assert_eq!(filter("Город", Test::Filled, Literal::Null).len(), 3);
    assert_eq!(after(Step::DropBlankRows).len(), 4);
    assert_eq!(after(Step::Skip(3)), ["Город,Товар №,Сумма", "-,-,-"]);
    assert_eq!(after(Step::First(1)).len(), 2);
    assert_eq!(after(Step::Distinct(vec![own("Город")])).len(), 4);
    assert_eq!(after(Step::Distinct(Vec::new())).len(), 5);
    assert_eq!(after(Step::DropErrors(Vec::new())).len(), 5);
}

#[test]
fn values_are_changed() {
    let step = Step::Replace {
        column: own("Город"),
        from: Literal::Null,
        to: Literal::Text(own("Нет")),
    };
    assert_eq!(after(step)[4], "Нет,-,-");
    let step = Step::Replace {
        column: own("Город"),
        from: Literal::Text(own("О")),
        to: Literal::Text(own("Т")),
    };
    assert_eq!(after(step)[1], "Тмск, чай ,5");
    assert_eq!(after(Step::FillDown(own("Город")))[4], "Омск,-,-");
    assert_eq!(after(Step::Trim(own("Товар №")))[1], "Омск,чай,5");
    let step = Step::Split {
        column: own("Товар №"),
        delimiter: own("о"),
        count: 2,
    };
    assert_eq!(
        after(step)[..3],
        [
            "Город,Товар №.1,Товар №.2,Сумма",
            "Омск, чай ,-,5",
            "Тверь,к,фе,7"
        ]
    );
}

#[test]
fn tables_are_grouped_joined_and_turned() {
    let step = |total| Step::Group {
        by: vec![own("Город")],
        column: own("Сумма"),
        total,
        name: own("Итог"),
    };
    assert_eq!(
        after(step(Total::Sum)),
        ["Город,Итог", "Омск,6", "Тверь,7", "-,-"]
    );
    assert_eq!(after(step(Total::Rows))[1..], ["Омск,2", "Тверь,1", "-,1"]);
    assert_eq!(after(step(Total::Max))[1], "Омск,5");
    let step = |join, columns| Step::Merge {
        query: own("Города и страны"),
        key: own("Город"),
        other: own("Имя"),
        columns,
        join,
        likeness: None,
    };
    let found = after(step(Join::Left, vec![own("Страна")]));
    assert_eq!(found[0], "Город,Товар №,Сумма,Города и страны.Страна");
    assert_eq!((found.len(), found[1].as_str()), (5, "Омск, чай ,5,Россия"));
    assert_eq!(after(step(Join::Inner, vec![own("Страна")])).len(), 3);
    assert_eq!(after(step(Join::Full, vec![own("Страна")])).len(), 6);
    assert_eq!(after(step(Join::Missing, Vec::new())).len(), 3);
    // С опечаткой ключ находится только при нечётком сравнении.
    let typo = TABLE
        .replace("\"Омск\"", "\"омcк\"")
        .replace("омcк", "Омскк");
    let step = |likeness| Step::Merge {
        query: own("Города и страны"),
        key: own("Город"),
        other: own("Имя"),
        columns: vec![own("Страна")],
        join: Join::Inner,
        likeness,
    };
    for (likeness, rows) in [(None, 1), (Some(80), 3), (Some(95), 1)] {
        let text = append(&typo, &step(likeness), Language::Russian).unwrap();
        assert_eq!(run(&text).len(), rows, "{text}");
    }
    let added = after(Step::Append(own("Города и страны")));
    assert_eq!(
        (added[0].as_str(), added.len()),
        ("Город,Товар №,Сумма,Имя,Страна", 7)
    );

    let step = Step::Pivot {
        names: own("Город"),
        values: own("Сумма"),
    };
    assert_eq!(after(step)[0], "Товар №,Омск,Тверь");
    let turned = after(Step::Unpivot(vec![own("Город"), own("Товар №")]));
    assert_eq!(
        turned[..2],
        ["Город,Товар №,Атрибут,Значение", "Омск, чай ,Сумма,5"]
    );
}

#[test]
fn headers_and_order() {
    let text = append(
        "{{\"А\", \"Б\"}, {1, 2}}",
        &Step::Index(own("i")),
        Language::English,
    );
    assert!(text.unwrap().starts_with("let\n    Source = {"));
    let raw = "#table({\"Column1\"}, {{\"Имя\"}, {\"x\"}})";
    let text = append(raw, &Step::Headers, Language::Russian).unwrap();
    assert_eq!(run(&text), ["Имя", "x"]);
    let step = Step::Sort {
        column: own("Сумма"),
        is_descending: true,
    };
    assert_eq!(after(step)[1], "Тверь,кофе,7");
}

/// Новый шаг не ломает то, что написано руками: замечания, вложенный `let`,
/// выражение после `in`.
#[test]
fn a_step_joins_a_hand_written_query() {
    let text = "let\n  A = let x = 1, y = {x, 2} in #table({\"n\"}, {{x}, {2}, {3}}), // первый, in\n  B = Table.Skip(A, 1) // второй\n  /* let in */\nin\n  Table.Reverse(B)";
    let text = text.replace("Table.Reverse", "Table.ReverseRows");
    let one = append(&text, &Step::First(1), Language::Russian).unwrap();
    assert!(one.contains("// второй") && one.contains("Результат = Table.ReverseRows(B)"));
    assert_eq!(run(&one), ["n", "3"]);
    let two = append(&one, &Step::First(5), Language::Russian).unwrap();
    assert!(two.contains("#\"Сохраненные первые строки1\""));
    assert_eq!(run(&two), ["n", "3"]);

    // Последний шаг снимается вместе со своим именем, замечания остаются.
    let back = remove(&two, "Сохраненные первые строки1").unwrap();
    assert_eq!(
        Document::steps(&back).unwrap(),
        Document::steps(&one).unwrap()
    );
    assert!(back.contains("// второй") && back.contains("// первый, in"));
    assert_eq!(run(&back), ["n", "3"]);
    assert!(remove(&text, "A").is_err());
    assert!(remove(TABLE, "A").is_err());

    // Ошибка в своей формуле не портит запрос.
    let step = Step::Custom {
        name: own("x"),
        formula: own("[a"),
    };
    assert!(append(&text, &step, Language::Russian).is_err());
}

/// Шаг в середине меняется вместе со ссылками на него. Столбец и поле записи с
/// тем же именем остаются прежними.
#[test]
fn steps_in_the_middle_are_edited() {
    let text = "let
    Источник = #table({\"Сумма\", \"B\"}, {{3, 1}, {1, 2}, {2, 3}}),
    Сумма = Table.Sort(Источник, {{\"Сумма\", Order.Ascending}}), // порядок
    #\"Два шага\" = Table.AddColumn(Сумма, \"C\", each [Сумма] + [Сумма = 1][Сумма]),
    Итог = Table.FirstN(#\"Два шага\", 2)
in
    Итог";
    assert_eq!(run(text), ["Сумма,B,C", "1,2,2", "2,3,3"]);
    let filter = Step::Filter {
        column: own("B"),
        test: Test::Different,
        value: Literal::Number(2.0),
    };
    let wider = insert(text, "Сумма", &filter, Language::Russian).unwrap();
    assert_eq!(
        Document::steps(&wider).unwrap()[2],
        "Строки с примененным фильтром"
    );
    assert_eq!(run(&wider), ["Сумма,B,C", "2,3,3", "3,1,4"]);
    assert!(wider.contains("// порядок") && wider.contains("[Сумма] + [Сумма = 1][Сумма]"));

    let shorter = remove(text, "Сумма").unwrap();
    assert_eq!(run(&shorter), ["Сумма,B,C", "3,1,4", "1,2,2"]);
    let shorter = remove(&wider, "Итог").unwrap();
    assert_eq!(run(&shorter).len(), 3);

    let named = rename(text, "Сумма", "По порядку").unwrap();
    assert_eq!(run(&named), run(text));
    assert!(named.contains("#\"По порядку\" = Table.Sort(") && named.contains("each [Сумма]"));
    assert!(rename(text, "Сумма", "Итог").is_err());
    assert!(rename(text, "Нет", "Да").is_err());
}
