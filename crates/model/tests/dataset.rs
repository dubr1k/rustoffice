//! Загрузка модели, ошибки связей, отчёт, отмена и большие таблицы.

mod support;

use ro_i18n::Language;
use ro_model::{
    CalculatedColumn, Dataset, Kind, Limits, Measure, Model, ModelField, ModelTable, PivotQuery,
    Relation, Report, ReportField, ReportFilter, ReportValue, Scalar, SortedColumn, SourceColumn,
    SourceTable, TableSource,
};

fn message(model: &Model) -> String {
    let fault = support::load(model).expect_err("ожидалась ошибка");
    fault.message(Language::English).to_owned()
}

#[test]
fn broken_models_are_explained() {
    let mut model = support::model();
    model.relations[0].to = ("Product".to_owned(), "Color".to_owned());
    assert!(message(&model).contains("duplicate values"));

    let mut model = support::model();
    model.tables[1].columns[0].formula = "Product[Sold] + 1".to_owned();
    assert!(message(&model).contains("Product[Sold]"));

    let mut model = support::model();
    model.relations[1].from.1 = "Nope".to_owned();
    assert!(message(&model).contains("Nope"));
}

#[test]
fn cyclic_measures_stop_with_an_error() {
    let mut model = support::model();
    for (name, formula) in [("A", "[B]"), ("B", "[A]")] {
        model.measures.push(Measure {
            name: name.to_owned(),
            table: "Sales".to_owned(),
            formula: formula.to_owned(),
            format: String::new(),
        });
    }
    let data = support::load(&model).expect("модель");
    let fault = data.query("{[A]}", &|| false).expect_err("цикл");
    assert!(fault.is_final);
}

#[test]
fn formulas_are_checked_without_evaluation() {
    let data = support::load(&support::model()).expect("модель");
    assert!(data.check("SUM(Sales[Qty])").is_ok());
    assert!(data.check("= [Total] / [Orders]").is_ok());
    for wrong in ["SUM(Sales[Nope])", "SUM(", "Typo", "NOPE(1)", "SUM()"] {
        assert!(data.check(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn calculated_tables_join_the_model() {
    let mut model = support::model();
    model.tables.push(ModelTable {
        name: "Colors".to_owned(),
        source: TableSource::Formula("DISTINCT(Product[Color])".to_owned()),
        columns: Vec::new(),
        date_column: None,
        sorted: Vec::new(),
    });
    model.relations.push(Relation {
        from: ("Product".to_owned(), "Color".to_owned()),
        to: ("Colors".to_owned(), "Color".to_owned()),
        is_active: true,
        both_ways: false,
    });
    let data = support::load(&model).expect("модель");
    // Отбор проходит через две связи подряд.
    let answer = data
        .query("{CALCULATE([Total], Colors[Color] = \"Red\")}", &|| false)
        .expect("ответ");
    assert_eq!(answer.rows, [[Scalar::Number(338.0)]]);
}

#[test]
fn reports_place_totals_and_headers() {
    let field = |table: &str, column: &str| ReportField {
        table: table.to_owned(),
        column: column.to_owned(),
    };
    let report = Report {
        rows: vec![field("Product", "Color")],
        columns: vec![field("Calendar", "Year")],
        values: vec![ReportValue {
            name: "Total".to_owned(),
            formula: String::new(),
        }],
        filters: vec![ReportFilter {
            table: "Customer".to_owned(),
            column: "City".to_owned(),
            values: vec!["Moscow".to_owned()],
        }],
        without_totals: false,
    };
    let data = support::load(&support::model()).expect("модель");
    let grid = data.report(&report, &|| false).expect("отчёт");
    let lines: Vec<String> = grid
        .cells
        .iter()
        .map(|line| {
            let cells = line.iter().map(|own| match own {
                Scalar::Blank => "-".to_owned(),
                Scalar::Number(number) => number.to_string(),
                Scalar::Text(text) => text.to_string(),
                other => format!("{other:?}"),
            });
            cells.collect::<Vec<_>>().join(" ")
        })
        .collect();
    assert_eq!(
        lines,
        [
            "Year 2025 2026 Grand Total",
            "Color Total Total Total",
            "(blank) - 7 7",
            "Blue 50 60 110",
            "Red 20 210 230",
            "Grand Total 70 277 347",
        ]
    );
    assert_eq!((grid.header_rows, grid.header_columns), (2, 1));
}

#[test]
fn large_tables_are_grouped_quickly_and_can_stop() {
    let count = 300_000;
    let numbers = |of: fn(u32) -> f64| (0..count).map(|at| Scalar::Number(of(at))).collect();
    let column = |name: &str, values| SourceColumn {
        name: name.to_owned(),
        kind: Kind::Number,
        values,
    };
    let keys: Vec<Scalar> = (0..1_000).map(|at| Scalar::Number(f64::from(at))).collect();
    let groups = (0..1_000)
        .map(|at| Scalar::text(format!("g{}", at % 20)))
        .collect();
    let sources = vec![
        SourceTable {
            name: "F".to_owned(),
            columns: vec![
                column("k", numbers(|at| f64::from(at % 1_000))),
                column("v", numbers(|at| f64::from(at % 7))),
            ],
        },
        SourceTable {
            name: "D".to_owned(),
            columns: vec![column("k", keys), column("g", groups)],
        },
    ];
    let model = Model {
        relations: vec![Relation {
            from: ("F".to_owned(), "k".to_owned()),
            to: ("D".to_owned(), "k".to_owned()),
            is_active: true,
            both_ways: false,
        }],
        ..Model::default()
    };
    let data = Dataset::load(
        &model,
        sources,
        0.0,
        Language::English,
        Limits::default(),
        &|| false,
    )
    .expect("модель");
    let text = "SUMMARIZECOLUMNS(D[g], \"s\", SUM(F[v]))";
    let answer = data.query(text, &|| false).expect("группы");
    assert_eq!(answer.rows.len(), 20);
    let total: f64 = answer
        .rows
        .iter()
        .map(|row| match row[1] {
            Scalar::Number(number) => number,
            _ => 0.0,
        })
        .sum();
    let expected: f64 = (0..count).map(|at| f64::from(at % 7)).sum();
    assert!((total - expected).abs() < 1e-6);
    let fault = data
        .query("SUMX(F, CALCULATE(SUM(F[v])))", &|| true)
        .expect_err("отмена");
    assert!(fault.is_final);
}

#[test]
fn malformed_text_never_panics() {
    let source = "DEFINE MEASURE Sales[x] = VAR a = 'T t'[c]] d] RETURN SUMX(FILTER(ALL(T), \
                  T[a] IN {1, \"b\"\"\"}), [M]) ^ 2 EVALUATE {(1, 2)} ORDER BY [Value1] DESC";
    for (at, _) in source.char_indices() {
        let _ = ro_model::syntax::query(&source[..at]);
        let _ = ro_model::syntax::query(&source[at..]);
        let _ = ro_model::syntax::expression(&source[at..]);
    }
}

/// Группы каждого уровня считает сама мера, а не сумма вложенных групп.
#[test]
fn a_pivot_counts_every_level_by_the_measure() {
    let field = |table: &str, column: &str| ReportField {
        table: table.to_owned(),
        column: column.to_owned(),
    };
    let data = support::load(&support::model()).expect("модель");
    let query = PivotQuery {
        rows: vec![field("Product", "Color"), field("Product", "Name")],
        columns: vec![field("Calendar", "Year")],
        filters: vec![(field("Customer", "City"), vec![Scalar::text("Moscow")])],
        values: vec![
            "[Total]".to_owned(),
            "DISTINCTCOUNT(Sales[CustomerId])".to_owned(),
        ],
    };
    let answer = data.pivot(&query, &|| false).expect("сводная");
    let name = |key: &Vec<Scalar>| {
        let parts = key.iter().map(|own| match own {
            Scalar::Blank => "(пусто)".to_owned(),
            Scalar::Number(number) => number.to_string(),
            Scalar::Text(text) => text.to_string(),
            other => format!("{other:?}"),
        });
        parts.collect::<Vec<_>>().join("/")
    };
    let rows: Vec<String> = answer.rows.iter().map(name).collect();
    assert_eq!(
        rows,
        [
            "",
            "(пусто)",
            "(пусто)/(пусто)",
            "Blue",
            "Blue/Box",
            "Red",
            "Red/Apple",
            "Red/Chair"
        ]
    );
    let columns: Vec<String> = answer.columns.iter().map(name).collect();
    assert_eq!(columns, ["", "2025", "2026"]);
    let number = |value| Scalar::Number(value);
    assert_eq!(answer.cells[0][0], [number(347.0), number(2.0)]);
    assert_eq!(answer.cells[5][2], [number(210.0), number(1.0)]);
    // Яблоки покупал один человек в оба года: два года не дают двух покупателей.
    assert_eq!(answer.cells[6][0], [number(80.0), number(1.0)]);
    // Отбор, при котором продаж нет, оставляет только пустые оси.
    let none = PivotQuery {
        filters: vec![(field("Customer", "City"), vec![Scalar::text("Omsk")])],
        ..query
    };
    let answer = data.pivot(&none, &|| false).expect("сводная");
    assert_eq!((answer.rows.len(), answer.columns.len()), (1, 1));
    assert_eq!(
        data.pivot_fields().len(),
        data.pivot_fields()
            .iter()
            .filter(|own| matches!(own, ModelField::Column { .. }))
            .count()
            + support::model().measures.len()
    );
}

/// Цвета идут не по алфавиту, а по цене: так же отчёт, сводная и VALUES.
#[test]
fn values_follow_the_order_of_another_column() {
    let mut model = support::model();
    let own = model.tables.iter_mut().find(|own| own.name == "Product");
    let own = own.expect("таблица");
    own.columns.push(CalculatedColumn {
        name: "Back".to_owned(),
        formula: "0 - Product[Id]".to_owned(),
    });
    own.sorted.push(SortedColumn {
        column: "Name".to_owned(),
        by: "Back".to_owned(),
    });
    let data = support::load(&model).expect("модель");
    let name = ReportField {
        table: "Product".to_owned(),
        column: "Name".to_owned(),
    };
    let order = |values: Vec<Scalar>| -> Vec<String> {
        let names = values.iter().filter(|own| !own.is_blank());
        names
            .map(|own| match own {
                Scalar::Text(text) => text.to_string(),
                other => format!("{other:?}"),
            })
            .collect()
    };
    let wanted = ["Desk", "Chair", "Box", "Apple"];
    assert_eq!(order(data.members_of(&name, &|| false).unwrap()), wanted);
    let report = Report {
        rows: vec![name],
        values: vec![ReportValue {
            name: "Total".to_owned(),
            formula: String::new(),
        }],
        ..Report::default()
    };
    let grid = data.report(&report, &|| false).expect("отчёт");
    let first = grid.cells[1..grid.cells.len() - 1].iter();
    let first = first
        .map(|line| line[0].clone())
        .filter(|own| *own != Scalar::text("(blank)"));
    assert_eq!(order(first.collect()), ["Chair", "Box", "Apple"]);

    let own = model.tables.iter_mut().find(|own| own.name == "Product");
    own.expect("таблица").sorted[0].by = "Nope".to_owned();
    assert!(message(&model).contains("Nope"));
}

#[test]
fn a_parent_chain_becomes_a_path() {
    let mut model = support::model();
    let own = model.tables.iter_mut().find(|own| own.name == "Product");
    let own = own.expect("таблица");
    for (name, formula) in [
        ("Parent", "IF(Product[Id] > 2, Product[Id] - 2)"),
        ("Path", "PATH(Product[Id], Product[Parent])"),
    ] {
        own.columns.push(CalculatedColumn {
            name: name.to_owned(),
            formula: formula.to_owned(),
        });
    }
    let data = support::load(&model).expect("модель");
    let answer = data
        .query(
            "ROW(\"p\", CONCATENATEX(Product, Product[Path], \" \"))",
            &|| false,
        )
        .expect("ответ");
    assert_eq!(answer.rows[0][0], Scalar::text("1 2 1|3 2|4"));

    // Товар подчинён сам себе.
    let own = model.tables.iter_mut().find(|own| own.name == "Product");
    let columns = &mut own.expect("таблица").columns;
    let parent = columns.iter_mut().find(|own| own.name == "Parent");
    parent.expect("столбец").formula = "Product[Id]".to_owned();
    assert!(message(&model).contains("its own parent"));
}
