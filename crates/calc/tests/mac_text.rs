//! Локальные форматы функции ТЕКСТ и серийные даты Excel 16.118 для Mac.

use ro_calc::{Book, Cell, CellKey, ErrorKind, TextPlatform, Value};
use ro_i18n::Language;

fn calculated(formula: &str, language: Language, platform: TextPlatform) -> Value {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").unwrap();
    let key = CellKey::new(sheet, Cell::parse("A1").unwrap());
    book.enter_formula(key, formula).unwrap();
    book.environment.language = language;
    book.environment.platform = platform;
    book.environment.now = 46375.0;
    book.calculate_all();
    book.value(key)
}

fn russian(formula: &str) -> Value {
    calculated(formula, Language::Russian, TextPlatform::Mac)
}

#[test]
fn text_rejects_an_invalid_mask_instead_of_changing_the_amount() {
    for code in [
        "0.0%",
        "#,##0.00",
        "0.00E+00",
        "0,00;0.00",
        "000.000.000-00",
        "# ?/?",
        "# ?/?",
        "# 0/8",
        "0,0e-00",
        "0,00 кг",
        "[Red]0,00",
        "b3",
        "[h]:mm",
        "General",
        "0:00",
        "0.abc",
        "0kg",
        "DD/MM/YYYY",
        "ЧЧ:ММ:СС,0000",
        "0/",
        "/00",
    ] {
        let formula = format!(r#"=TEXT(0.285,"{code}")"#);
        assert_eq!(
            russian(&formula),
            Value::Error(ErrorKind::Value),
            "{formula}"
        );
    }
    let en = r#"=TEXT(0.285,"0.0%")"#;
    assert_eq!(
        calculated(en, Language::English, TextPlatform::Mac),
        Value::text("28.5%")
    );
    assert_eq!(russian(r#"=TEXT(0.285,"0,0%")"#), Value::text("28,5%"));
}

#[test]
fn text_distinguishes_space_for_scaling_from_a_literal_space() {
    for (code, expected) in [
        ("# ##0,00", "46 375,51"),
        ("0,00E+00", "4,64E+04"),
        (r"0\.00", "463.76"),
        (r#"0"."00"#, "463.76"),
        (r#""x.y"0"#, "x.y46376"),
        ("0.", "46376."),
        ("0 ", "46"),
        (r#"0,00 "руб.""#, "46,38руб."),
        (r#"0,00\ "руб.""#, "46375,51 руб."),
        ("0,00 ₽", "46375,51 ₽"),
        (r"#\ ?/?", "46375 1/2"),
        (r#"#" "?/?"#, "46375 1/2"),
        ("[красный]0,00", "46375,51"),
        ("[Синий]0", "46376"),
    ] {
        let formula = format!(r#"=TEXT(46375.5123,"{}")"#, code.replace('"', "\"\""));
        assert_eq!(russian(&formula), Value::text(expected), "{formula}");
    }
}

#[test]
fn month_and_minute_have_distinct_codes_in_local_text() {
    for (code, expected) in [
        ("ДД.ММ.ГГГГ ЧЧ:ММ:СС", "19.12.2026 12:17:43"),
        ("дд.мм.гггг чч:мм", "19.17.2026 12:17"),
        ("ДД ММММ ГГГГ", "19 декабрь 2026"),
        ("ЧЧ:ММ:СС,000", "12:17:42,720"),
        ("[$-409]ДД ММММ ГГГГ", "19 December 2026"),
        ("yyyy-mm-dd hh:mm", "yyyy-mm-dd hh:mm"),
        ("мММм", "171217"),
        ("[ч]:мм", "1113012:17"),
        ("A/P", "P"),
        ("ДД,00", "19,72"),
        ("ДД/ММ/ГГГГ", "19/12/2026"),
        ("bbb ММ ДД", "2569 12 19"),
        ("b-ГГГГ", "69-2026"),
        ("gДД", "19"),
        ("[чЧ]", "1113012"),
        ("B1ДД.ММ.ГГГГ", "19.12.2026"),
    ] {
        let formula = format!(r#"=TEXT(46375.5123,"{code}")"#);
        assert_eq!(russian(&formula), Value::text(expected), "{formula}");
    }
    let formula = r#"=TEXT(46375.5123,"yyyy-mm-dd hh:mm")"#;
    for (language, platform) in [
        (Language::Russian, TextPlatform::Windows),
        (Language::English, TextPlatform::Mac),
    ] {
        assert_eq!(
            calculated(formula, language, platform),
            Value::text("2026-12-19 12:17")
        );
    }
}

#[test]
fn datevalue_on_mac_requires_a_local_month_or_a_numeric_date() {
    for text in [
        "5 июль 2011",
        "5 июл. 2011",
        "5июл2011",
        "05.07.11",
        "2011-07-05",
        "05.07.2011 12:45",
    ] {
        let formula = format!(r#"=DATEVALUE("{text}")"#);
        assert_eq!(russian(&formula), Value::Number(40729.0), "{formula}");
    }
    for text in [
        "5 июля 2011",
        "5 July 2011",
        "29.2",
        "3..5",
        "5.7.11.",
        "12.0",
        "32.2",
        "5 7 11",
        "2022.12",
    ] {
        let formula = format!(r#"=DATEVALUE("{text}")"#);
        assert_eq!(
            russian(&formula),
            Value::Error(ErrorKind::Value),
            "{formula}"
        );
    }
    for (text, date) in [
        ("3.5", 46145.0),
        ("29.02.1900", 60.0),
        ("12.31", 11658.0),
        ("12.2022", 44896.0),
    ] {
        let formula = format!(r#"=DATEVALUE("{text}")"#);
        assert_eq!(russian(&formula), Value::Number(date), "{formula}");
    }
    assert_eq!(
        calculated(
            r#"=DATEVALUE("5 июля 2011")"#,
            Language::Russian,
            TextPlatform::Windows
        ),
        Value::Number(40729.0)
    );
}

#[test]
fn numbervalue_respects_explicit_separators_before_trying_a_date() {
    for (args, value) in [
        (r#""3.5%""#, 461.45),
        (r#""3.5%",".",",""#, 0.035),
        (r#""3.5%",",",".""#, 0.35),
        (r#""3,5%""#, 0.035),
        (r#""05.07.2011%""#, 407.29),
        (r#""5 июл. 2011""#, 40729.0),
        (r#""3.5%%""#, 4.6145),
        (r#""16:48""#, 0.7),
        (r#""12,5%""#, 0.125),
        (r#""1 200,50%""#, 12.005),
        (r#""5/7/11""#, 40729.0),
    ] {
        let formula = format!("=NUMBERVALUE({args})");
        let Value::Number(actual) = russian(&formula) else {
            panic!("{formula}")
        };
        assert!((actual - value).abs() < 1e-10, "{formula} = {actual}");
    }
    for args in [
        r#""05.07.2011",".",",""#,
        r#""3%5%""#,
        r#""1.234""#,
        r#""3,5.2""#,
        r#""-3.5""#,
    ] {
        let formula = format!("=NUMBERVALUE({args})");
        assert_eq!(
            russian(&formula),
            Value::Error(ErrorKind::Value),
            "{formula}"
        );
    }
}

#[test]
fn the_1904_calendar_shifts_dates_but_not_durations_or_plain_numbers() {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").unwrap();
    let key = |n| CellKey::new(sheet, Cell::parse(&format!("A{n}")).unwrap());
    let cases = [
        (r#"=DATEVALUE("01.01.1904")"#, Value::Number(0.0)),
        (
            r#"=DATEVALUE("01.01.1903")"#,
            Value::Error(ErrorKind::Value),
        ),
        (r#"=DATEVALUE("3.5")"#, Value::Number(44683.0)),
        (r#"=DATEVALUE("16:48")"#, Value::Number(0.0)),
        (r#"=NUMBERVALUE("3.5%")"#, Value::Number(446.83)),
        (
            r#"=NUMBERVALUE("01.01.1900")"#,
            Value::Error(ErrorKind::Value),
        ),
        (r#"=NUMBERVALUE("05.07.11")"#, Value::Number(39267.0)),
        (r#"=NUMBERVALUE("16:48")"#, Value::Number(0.7)),
        (r#"=NUMBERVALUE("2,3")"#, Value::Number(2.3)),
    ];
    for (i, (formula, _)) in cases.iter().enumerate() {
        book.enter_formula(key(i + 1), formula).unwrap();
    }
    book.environment.language = Language::Russian;
    book.environment.platform = TextPlatform::Mac;
    book.environment.now = 46375.0;
    book.settings.date_1904 = true;
    book.calculate_all();
    for (i, (formula, expected)) in cases.into_iter().enumerate() {
        assert_eq!(book.value(key(i + 1)), expected, "{formula}");
    }
}

#[test]
fn missing_phonetic_text_in_a_range_is_unavailable_on_mac() {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").unwrap();
    let key = |address| CellKey::new(sheet, Cell::parse(address).unwrap());
    book.set_value(key("B1"), Value::text("Миндаль")).unwrap();
    book.enter_formula(key("A1"), "=PHONETIC(B1)").unwrap();
    book.enter_formula(key("A2"), "=PHONETIC(B1:B2)").unwrap();
    book.enter_formula(key("A3"), "=PHONETIC(B2)").unwrap();
    book.environment.language = Language::Russian;
    book.environment.platform = TextPlatform::Mac;
    book.calculate_all();
    for addr in ["A1", "A2", "A3"] {
        assert_eq!(book.value(key(addr)), Value::Error(ErrorKind::Na));
    }
    book.environment.platform = TextPlatform::Windows;
    book.calculate_all();
    assert_eq!(book.value(key("A1")), Value::text("Миндаль"));
}

#[test]
fn the_text_section_preserves_the_numeric_value_and_its_sign() {
    for (formula, expected) in [
        (r#"=TEXT(-123.55555,"@")"#, "-123,55555"),
        (r#"=TEXT(46375.5123,"B2@")"#, "46375,5123"),
        (r#"=TEXT(46375.999999,"B2@")"#, "46376"),
        (r#"=TEXT(0,"@@")"#, "0"),
        (r#"=TEXT(-50,"0;""X""@")"#, "-50"),
        (r#"=TEXT(-50,"0;0;@")"#, "50"),
        (r#"=TEXT(-50,"""X"";@")"#, "-X"),
        (r#"=TEXT(123,"""шт.""@")"#, "123"),
        (r#"=TEXT("abc","""шт.""@")"#, "шт.abc"),
        (r#"=TEXT("abc","@@")"#, "abcabc"),
        (r#"=TEXT("abc","0;0;0;""X""@")"#, "Xabc"),
        (r#"=TEXT(123,"0""@""")"#, "123@"),
    ] {
        assert_eq!(russian(formula), Value::text(expected), "{formula}");
    }
}

#[test]
fn the_text_placeholder_cannot_mix_with_numbers_or_precede_a_section() {
    for mask in [
        "@;@",
        "@;0",
        "@;0;0;@",
        "0@",
        "@0",
        "B2@ДД",
        "[ч]@",
        "@Основной",
        "Основной@",
        "@%",
        "[>=0]@",
        "0;0;0;0;@",
        "@,",
    ] {
        for input in ["123", r#""abc""#] {
            let formula = format!(r#"=TEXT({input},"{mask}")"#);
            assert_eq!(
                russian(&formula),
                Value::Error(ErrorKind::Value),
                "{formula}"
            );
        }
    }
}
