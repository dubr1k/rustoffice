//! Адреса, наборы и значения MDX на модели продаж.
//!
//! Суммы по строкам продаж: яблоки 88, коробки 110, стулья 250, товар без
//! справочника 7, всего 455.

mod support;

use ro_model::{Dataset, Kpi, KpiPart, MemberFault, MemberOrder, Scalar};

fn data() -> Dataset {
    support::load(&support::model()).expect("модель")
}

fn names(data: &Dataset, set: &str) -> Vec<String> {
    sorted(data, set, MemberOrder::Kept, None)
}

fn sorted(data: &Dataset, set: &str, order: MemberOrder, by: Option<&str>) -> Vec<String> {
    data.member_set(&[set], order, by, &|| false)
        .unwrap_or_else(|fault| panic!("{set}: {fault:?}"))
        .iter()
        .map(|own| own.caption.to_string())
        .collect()
}

fn value(data: &Dataset, parts: &[&str]) -> Result<Scalar, MemberFault> {
    let parts: Vec<Vec<&str>> = parts.iter().map(|own| vec![*own]).collect();
    data.member_value(&parts, &|| false)
}

fn number(data: &Dataset, parts: &[&str]) -> f64 {
    match value(data, parts) {
        Ok(Scalar::Number(number)) => number,
        other => panic!("{parts:?}: {other:?}"),
    }
}

const TOTAL: &str = "[Measures].[Total]";

#[test]
fn members_are_found_by_key_caption_and_level() {
    let data = data();
    for text in [
        "[Product].[Color].&[Red]",
        "[Product].[Color].[All].[Red]",
        "[product].[color].[red]",
        "[Product].[Color].[Color].&[Red]",
        "{[Product].[Color].&[Red]}",
        " ( [Product].[Color].&[Red] ) ",
    ] {
        let own = data.member(&[text]).expect(text);
        assert_eq!(&*own.name, "[Product].[Color].&[Red]", "{text}");
        assert_eq!(&*own.caption, "Red");
    }
    let own = data.member(&["[Product].[Color]"]).unwrap();
    assert_eq!(
        (&*own.name, &*own.caption),
        ("[Product].[Color].[All]", "All")
    );
    let own = data.member(&["[Product].[Id].&[2]"]).unwrap();
    assert_eq!(&*own.caption, "2");
    let own = data
        .member(&["[Calendar].[Date].&[2026-03-01T00:00:00]"])
        .unwrap();
    assert_eq!(&*own.name, "[Calendar].[Date].&[2026-03-01T00:00:00]");
    let own = data
        .member(&["[Product].[Color].&[Red]", "[Customer].[City].&[Kazan]"])
        .unwrap();
    assert_eq!(
        &*own.name,
        "([Product].[Color].&[Red],[Customer].[City].&[Kazan])"
    );
    assert_eq!(&*own.caption, "Kazan");
    assert_eq!(data.member(&[&own.name]).unwrap(), own);
}

#[test]
fn wrong_addresses_are_missing_members() {
    let data = data();
    for text in [
        "",
        "Red",
        "[Product]",
        "[Product].[Color].&[Pink]",
        "[Product].[Nope].&[Red]",
        "[Measures].[Nope]",
        "[Product].[Color].&[Red",
        "([Product].[Color].&[Red],[Product].[Color].&[Blue])",
        "[Product].[Color].Children",
        "[Product].[Color].&[Red].[X]",
    ] {
        let fault = data.member(&[text]).expect_err(text);
        assert!(matches!(fault, MemberFault::Missing(_)), "{text}");
    }
    let deep = "(".repeat(100_000);
    assert!(data.member(&[&deep]).is_err());
    let deep = "-".repeat(100_000);
    assert!(data.member(&[&deep]).is_err());
}

#[test]
fn values_follow_members_and_relations() {
    let data = data();
    assert_eq!(number(&data, &[TOTAL]), 455.0);
    assert_eq!(number(&data, &[TOTAL, "[Product].[Color].&[Red]"]), 338.0);
    assert_eq!(number(&data, &[TOTAL, "[Product].[Color].[All]"]), 455.0);
    assert_eq!(
        number(&data, &[TOTAL, "[Customer].[City].&[Moscow]"]),
        347.0
    );
    assert_eq!(
        number(
            &data,
            &[
                TOTAL,
                "([Product].[Color].&[Red],[Customer].[City].&[Kazan])"
            ]
        ),
        108.0
    );
    // Набор складывает свои члены, а не заменяет отбор.
    let set = "{[Product].[Color].&[Red],[Product].[Color].&[Blue]}";
    assert_eq!(number(&data, &[TOTAL, set]), 448.0);
    assert_eq!(
        number(&data, &[TOTAL, set, "[Product].[Color].&[Blue]"]),
        110.0
    );
    let pairs = "{([Product].[Color].&[Red],[Customer].[City].&[Kazan]),\
                  ([Product].[Color].&[Blue],[Customer].[City].&[Moscow])}";
    assert_eq!(number(&data, &[TOTAL, pairs]), 218.0);
    assert_eq!(
        value(&data, &[TOTAL, "[Product].[Color].&[Green]"]),
        Ok(Scalar::Blank)
    );
}

#[test]
fn a_value_needs_one_measure_and_different_columns() {
    let data = data();
    let red = "[Product].[Color].&[Red]";
    let blue = "[Product].[Color].&[Blue]";
    for parts in [
        vec![red],
        vec![TOTAL, "[Measures].[Orders]"],
        vec![TOTAL, red, blue],
        vec![TOTAL, "[Product].[Color].&[Pink]"],
    ] {
        let fault = value(&data, &parts).expect_err("ошибка");
        assert!(matches!(fault, MemberFault::Missing(_)), "{parts:?}");
    }
}

#[test]
fn sets_list_order_and_filter_members() {
    let data = data();
    let children = "[Product].[Color].[All].Children";
    assert_eq!(names(&data, children), ["Blue", "Green", "Red"]);
    assert_eq!(
        names(&data, "[Product].[Color].children"),
        ["Blue", "Green", "Red"]
    );
    assert_eq!(
        names(&data, "[Product].[Color].Members"),
        ["All", "Blue", "Green", "Red"]
    );
    assert_eq!(
        names(&data, "[Product].[Color].[Color].Members"),
        ["Blue", "Green", "Red"]
    );
    assert_eq!(
        names(&data, "[Product].[Id].&[2]:[Product].[Id].&[3]"),
        ["2", "3"]
    );
    for (set, wanted) in [
        ("TopCount({0}, 1, {1})", vec!["Red"]),
        ("BottomCount({0}, 2, {1})", vec!["Green", "Blue"]),
        ("Order({0}, {1}, DESC)", vec!["Red", "Blue", "Green"]),
        ("Filter({0}, {1} > 100 AND {1} < 200)", vec!["Blue"]),
        ("Filter({0}, NOT {1} > 100)", vec!["Green"]),
        ("NonEmpty({0}, {1})", vec!["Blue", "Red"]),
        ("TopPercent({0}, 50, {1})", vec!["Red"]),
        ("TopSum({0}, 400, {1})", vec!["Red", "Blue"]),
        (
            "Except({0}, {[Product].[Color].&[Red]})",
            vec!["Blue", "Green"],
        ),
        ("Intersect({0}, {[Product].[Color].&[Red]})", vec!["Red"]),
        (
            "Union({0}, {[Product].[Color].&[Red]})",
            vec!["Blue", "Green", "Red"],
        ),
        ("Head({0}, 2)", vec!["Blue", "Green"]),
        ("Tail({0})", vec!["Red"]),
        ("{}", vec![]),
    ] {
        let set = set.replace("{0}", children).replace("{1}", TOTAL);
        assert_eq!(names(&data, &set), wanted, "{set}");
    }
    let pairs = data
        .member_set(
            &["[Product].[Color].Children * [Customer].[City].Children"],
            MemberOrder::Kept,
            None,
            &|| false,
        )
        .unwrap();
    assert_eq!(pairs.len(), 6);
    assert_eq!(
        &*pairs[0].name,
        "([Product].[Color].&[Blue],[Customer].[City].&[Kazan])"
    );
    let by = MemberOrder::ByValue {
        is_descending: true,
    };
    assert_eq!(
        sorted(&data, children, by, Some(TOTAL)),
        ["Red", "Blue", "Green"]
    );
    let by = MemberOrder::ByCaption {
        is_descending: true,
    };
    assert_eq!(sorted(&data, children, by, None), ["Red", "Green", "Blue"]);
    let by = MemberOrder::Natural {
        is_descending: true,
    };
    let ids = "[Product].[Id].Children";
    assert_eq!(sorted(&data, ids, by, None), ["4", "3", "2", "1"]);
    for wrong in [
        "{[Product].[Color].&[Red],[Customer].[City].&[Kazan]}",
        "Nope([Product].[Color].Children)",
        "1 + 2",
        "TopCount([Product].[Color].Children)",
    ] {
        let found = data.member_set(&[wrong], MemberOrder::Kept, None, &|| false);
        assert!(found.is_err(), "{wrong}");
    }
}

#[test]
fn only_common_properties_are_known() {
    let data = data();
    let red = "[Product].[Color].&[Red]";
    assert_eq!(
        data.member_property(red, "member_unique_name").unwrap(),
        Scalar::text(red)
    );
    assert_eq!(
        data.member_property("[Product].[Id].&[2]", "MEMBER_KEY")
            .unwrap(),
        Scalar::Number(2.0)
    );
    assert!(data.member_property(red, "Weight").is_err());
}

#[test]
fn a_kpi_adds_its_goal_and_status() {
    let mut model = support::model();
    let red = "[Product].[Color].&[Red]";
    let blue = "[Product].[Color].&[Blue]";
    let green = "[Product].[Color].&[Green]";
    for (is_lower_better, statuses) in [(false, [1.0, 0.0]), (true, [-1.0, 1.0])] {
        // Красные 338 — это 169 % цели, синие 110 — 55 %.
        model.kpis = vec![Kpi {
            measure: "Total".to_owned(),
            goal: "100 * 2".to_owned(),
            low: if is_lower_better { 60 } else { 50 },
            high: 100,
            is_lower_better,
            status: None,
        }];
        let data = support::load(&model).expect("модель");
        let goal = data.kpi_member("total", KpiPart::Goal).unwrap();
        assert_eq!(&*goal.name, "[Measures].[Total Goal]");
        assert_eq!(number(&data, &[&goal.name, blue]), 200.0);
        let status = data.kpi_member("Total", KpiPart::Status).unwrap();
        assert_eq!(number(&data, &[&status.name, red]), statuses[0]);
        assert_eq!(number(&data, &[&status.name, blue]), statuses[1]);
        assert_eq!(value(&data, &[&status.name, green]), Ok(Scalar::Blank));
        let value = data.kpi_member("Total", KpiPart::Value).unwrap();
        assert_eq!(&*value.name, TOTAL);
        assert!(data.kpi_member("Orders", KpiPart::Goal).is_err());
        assert_eq!(names(&data, "[Measures].Members").len(), 4);
    }
}

#[test]
fn measures_may_name_their_own_columns_without_the_table() {
    let mut model = support::model();
    let measure = |name: &str, formula: &str| ro_model::Measure {
        name: name.to_owned(),
        table: "Sales".to_owned(),
        formula: formula.to_owned(),
        format: String::new(),
    };
    model
        .measures
        .push(measure("Short", "SUM([Qty]) + COUNTROWS(VALUES([Big]))"));
    model.measures.push(measure("Wrong", "SUM([Nope])"));
    model.kpis = vec![Kpi {
        measure: "Short".to_owned(),
        goal: "MAX([Price])".to_owned(),
        low: 0,
        high: 0,
        is_lower_better: false,
        status: Some("IF([Short] > [Short Goal], 7, 8)".to_owned()),
    }];
    let data = support::load(&model).expect("модель");
    // Штук 51, значений «yes» и «no» два, наибольшая цена 50.
    assert_eq!(number(&data, &["[Measures].[Short]"]), 53.0);
    assert_eq!(number(&data, &["[Measures].[Short Status]"]), 7.0);
    assert!(value(&data, &["[Measures].[Wrong]"]).is_err());
}
