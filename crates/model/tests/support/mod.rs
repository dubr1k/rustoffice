//! Небольшая модель продаж. Одна продажа без товара, один товар без продаж.

use ro_calc::datetime::{Date, to_serial};
use ro_i18n::Language;
use ro_model::{
    CalculatedColumn, Dataset, Fault, Kind, Limits, Measure, Model, ModelTable, Relation, Scalar,
    SourceColumn, SourceTable, TableSource,
};

pub fn day(year: i32, month: u32, day: u32) -> Scalar {
    Scalar::Date(to_serial(Date { year, month, day }))
}

fn column(name: &str, kind: Kind, values: Vec<Scalar>) -> SourceColumn {
    SourceColumn {
        name: name.to_owned(),
        kind,
        values,
    }
}

fn texts(items: &[&str]) -> Vec<Scalar> {
    items.iter().map(Scalar::text).collect()
}

fn numbers(items: &[f64]) -> Vec<Scalar> {
    items.iter().map(|own| Scalar::Number(*own)).collect()
}

pub fn sources() -> Vec<SourceTable> {
    let start = to_serial(Date {
        year: 2025,
        month: 1,
        day: 1,
    });
    let days: Vec<f64> = (0..730).map(|at| start + f64::from(at)).collect();
    vec![
        SourceTable {
            name: "Sales".to_owned(),
            columns: vec![
                column(
                    "Date",
                    Kind::Date,
                    vec![
                        day(2025, 1, 10),
                        day(2025, 1, 20),
                        day(2025, 2, 5),
                        day(2025, 7, 1),
                        day(2026, 1, 15),
                        day(2026, 2, 10),
                        day(2026, 2, 28),
                        day(2026, 3, 1),
                    ],
                ),
                column(
                    "Ship",
                    Kind::Date,
                    vec![
                        day(2025, 2, 1),
                        day(2025, 2, 2),
                        day(2025, 2, 6),
                        day(2025, 7, 2),
                        day(2026, 2, 1),
                        day(2026, 2, 11),
                        day(2026, 3, 2),
                        day(2026, 3, 2),
                    ],
                ),
                column(
                    "ProductId",
                    Kind::Number,
                    numbers(&[1.0, 2.0, 1.0, 3.0, 1.0, 2.0, 9.0, 3.0]),
                ),
                column(
                    "CustomerId",
                    Kind::Number,
                    numbers(&[1.0, 1.0, 2.0, 2.0, 1.0, 3.0, 3.0, 1.0]),
                ),
                column(
                    "Qty",
                    Kind::Number,
                    numbers(&[10.0, 5.0, 4.0, 2.0, 20.0, 6.0, 1.0, 3.0]),
                ),
                column(
                    "Price",
                    Kind::Number,
                    numbers(&[2.0, 10.0, 2.0, 50.0, 3.0, 10.0, 7.0, 50.0]),
                ),
            ],
        },
        SourceTable {
            name: "Product".to_owned(),
            columns: vec![
                column("Id", Kind::Number, numbers(&[1.0, 2.0, 3.0, 4.0])),
                column(
                    "Name",
                    Kind::Text,
                    texts(&["Apple", "Box", "Chair", "Desk"]),
                ),
                column("Color", Kind::Text, texts(&["Red", "Blue", "Red", "Green"])),
            ],
        },
        SourceTable {
            name: "Customer".to_owned(),
            columns: vec![
                column("Id", Kind::Number, numbers(&[1.0, 2.0, 3.0])),
                column("City", Kind::Text, texts(&["Moscow", "Kazan", "Moscow"])),
            ],
        },
        SourceTable {
            name: "Calendar".to_owned(),
            columns: vec![column(
                "Date",
                Kind::Date,
                days.into_iter().map(Scalar::Date).collect(),
            )],
        },
    ]
}

fn table(name: &str, columns: &[(&str, &str)]) -> ModelTable {
    ModelTable {
        name: name.to_owned(),
        source: TableSource::Sheet(name.to_owned()),
        columns: columns
            .iter()
            .map(|(name, formula)| CalculatedColumn {
                name: (*name).to_owned(),
                formula: (*formula).to_owned(),
            })
            .collect(),
        date_column: (name == "Calendar").then(|| "Date".to_owned()),
        sorted: Vec::new(),
    }
}

fn relation(from: (&str, &str), to: (&str, &str), is_active: bool) -> Relation {
    Relation {
        from: (from.0.to_owned(), from.1.to_owned()),
        to: (to.0.to_owned(), to.1.to_owned()),
        is_active,
        both_ways: false,
    }
}

pub fn model() -> Model {
    let measures = [
        ("Total", "SUM(Sales[Amount])"),
        ("Orders", "COUNTROWS(Sales)"),
        (
            "Last Year",
            "CALCULATE([Total], SAMEPERIODLASTYEAR('Calendar'[Date]))",
        ),
        ("YTD", "TOTALYTD([Total], 'Calendar'[Date])"),
    ];
    Model {
        tables: vec![
            // Столбец опирается на другой вычисляемый столбец ниже по списку.
            table(
                "Sales",
                &[
                    ("Big", "IF(Sales[Amount] > 60, \"yes\", \"no\")"),
                    ("Amount", "Sales[Qty] * Sales[Price]"),
                ],
            ),
            table("Product", &[("Sold", "CALCULATE(SUM(Sales[Qty]))")]),
            table("Customer", &[]),
            table(
                "Calendar",
                &[
                    ("Year", "YEAR('Calendar'[Date])"),
                    ("Month", "MONTH('Calendar'[Date])"),
                ],
            ),
        ],
        relations: vec![
            relation(("Sales", "ProductId"), ("Product", "Id"), true),
            relation(("Sales", "CustomerId"), ("Customer", "Id"), true),
            relation(("Sales", "Date"), ("Calendar", "Date"), true),
            relation(("Sales", "Ship"), ("Calendar", "Date"), false),
        ],
        measures: measures
            .iter()
            .map(|(name, formula)| Measure {
                name: (*name).to_owned(),
                table: "Sales".to_owned(),
                formula: (*formula).to_owned(),
                format: String::new(),
            })
            .collect(),
        ..Model::default()
    }
}

pub fn load(model: &Model) -> Result<Dataset, Fault> {
    Dataset::load(
        model,
        sources(),
        46_389.5,
        Language::English,
        Limits::default(),
        &|| false,
    )
}
