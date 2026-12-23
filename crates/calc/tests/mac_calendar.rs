//! ТЕКСТ в Excel 16.118 для Mac с русским языком. Календарь хранится в книге.

use ro_calc::{Book, Cell, CellKey, ErrorKind, TextPlatform, Value};
use ro_i18n::Language;

fn text(serial: &str, mask: &str, date_1904: bool) -> Value {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").unwrap();
    let key = CellKey::new(sheet, Cell::new(0, 0));
    let formula = format!(r#"=TEXT({serial},"{}")"#, mask.replace('"', "\"\""));
    book.enter_formula(key, &formula).unwrap();
    book.environment.language = Language::Russian;
    book.environment.platform = TextPlatform::Mac;
    book.settings.date_1904 = date_1904;
    book.calculate_all();
    book.value(key)
}

#[test]
fn negative_time_and_elapsed_hours_use_the_book_date_system() {
    for (serial, mask, expected) in [
        ("-0.5", "ЧЧ:ММ", "-12:00"),
        ("-1.2", "[ч]:мм", "-28:48"),
        ("-1.2", "ДД.ММ.ГГГГ", "-02.01.1904"),
        ("-0.5", "ДД;ЧЧ:мм", "12:00"),
        ("0", "[ч]:мм", "0:00"),
        ("1", "[ч]:мм", "24:00"),
        ("1.5", "[м]", "2160"),
        ("1.5", "[с]", "129600"),
    ] {
        assert_eq!(
            text(serial, mask, true),
            Value::text(expected),
            "{serial} {mask}"
        );
    }
    assert_eq!(text("-0.5", "[м]", false), Value::text("-720"));
    assert_eq!(text("30000000", "[ч]", false), Value::text("720000000"));
    for mask in ["ДД.ММ.ГГГГ", "ЧЧ:мм", "[ч]:мм", "ДД;ЧЧ:мм"] {
        assert_eq!(
            text("-0.5", mask, false),
            Value::Error(ErrorKind::Value),
            "{mask}"
        );
    }
}

#[test]
fn midnight_is_rounded_before_choosing_the_day() {
    let value = "46375.999999";
    for (mask, expected) in [
        ("ДД.ММ.ГГГГ", "20.12.2026"),
        ("ЧЧ:мм", "00:00"),
        ("ЧЧ:мм:сс", "00:00:00"),
        ("[ч]:мм", "1113024:00"),
        ("ЧЧ:мм:сс,000", "23:59:59,914"),
    ] {
        assert_eq!(text(value, mask, false), Value::text(expected), "{mask}");
    }
    assert_eq!(text("46375.999994", "ЧЧ:мм", false), Value::text("23:59"));
    assert_eq!(
        text("2958465.999999", "ДД", false),
        Value::Error(ErrorKind::Value)
    );
    assert_eq!(
        text("2957003.999999", "ДД", true),
        Value::Error(ErrorKind::Value)
    );
}

#[test]
fn hijri_dates_keep_calendar_and_time_codes_separate() {
    for (serial, mask, expected) in [
        ("46375.5123", "b2", ""),
        ("46375.5123", "b2дд.мм.гггг", "10.17.1448"),
        ("46375.5123", "B2ДД.ММ.ГГГГ", "10.07.1448"),
        ("46375.5123", "B2ДД.ММ.ГГГГ ЧЧ:ММ:СС", "10.07.1448 12:17:43"),
        ("46375.999999", "B2ДД.ММ.ГГГГ", "11.07.1448"),
        ("46375", "B2B2ДД.ММ.ГГГГ", "10.07.1448"),
        ("46375", r#""B2"ДД.ММ.ГГГГ"#, "B219.12.2026"),
        ("46375", "B1ДД.ММ.ГГГГ", "19.12.2026"),
        ("46375", "B2ДД.ММ.ГГГГ;B1ДД.ММ.ГГГГ", "10.07.1448"),
        ("46375", "B2ДДД Д МММ ГГГГ", "السبت 10 رجب 1448"),
        ("46375", "B2[$-419]ДД ММММ ГГГГ", "10 раджаб 1448"),
        ("46375", "B2[$-409]ДД ММММ ГГГГ", "10 Rajab 1448"),
        ("46375", "[$-409]B2ДД МММ ГГГГ", "19 Dec 2026"),
        ("46254", "B2ММММ", "ربيع\u{a0}الأول"),
        ("46375", "B2МММММ", "ر"),
    ] {
        assert_eq!(
            text(serial, mask, false),
            Value::text(expected),
            "{serial} {mask}"
        );
    }
    assert_eq!(
        text("44913.5123", "B2ДД.ММ.ГГГГ", true),
        Value::text("10.07.1448")
    );
    for code in ["B1B2ДД", "B2B1ДД", "ДДB2", "B2ДДB2", "B20", "B2#", "B3ГГ"] {
        assert_eq!(
            text("46375", code, false),
            Value::Error(ErrorKind::Value),
            "{code}"
        );
    }
}

#[test]
fn hijri_boundaries_include_the_fictitious_excel_day_and_leap_month() {
    for (serial, expected) in [
        ("0", "29.08.1317"),
        ("0.285", "29.08.1317"),
        ("1", "29.08.1317"),
        ("2", "01.09.1317"),
        ("59", "28.10.1317"),
        ("61", "29.10.1317"),
        ("62", "01.11.1317"),
        ("49023", "30.12.1455"),
        ("49024", "01.01.1456"),
        ("49377", "29.12.1456"),
        ("49378", "01.01.1457"),
        ("2958465", "03.04.9666"),
    ] {
        assert_eq!(
            text(serial, "B2ДД.ММ.ГГГГ", false),
            Value::text(expected),
            "{serial}"
        );
    }
    assert_eq!(
        text("60", "B2ДД.ММ.ГГГГ", false),
        Value::Error(ErrorKind::Value)
    );
    assert_eq!(text("60", "B2ДД.ММ.ГГГГ", true), Value::text("14.12.1321"));
}

#[test]
fn the_locale_before_the_calendar_controls_the_date_and_the_names() {
    for (serial, mask, expected) in [
        ("46375", "[$-419]B2ДД МММ ГГГГ", "19 дек. 2026"),
        (
            "46375",
            "[$-401]B2ДД.ММ.ГГГГ ММММ ДДД",
            "19.12.2026 ديسمبر السبت",
        ),
        ("46037", "B1[$-401]ДД МММ ГГГГ", "15 يناير 2026"),
        ("46037", "B1[$-419]МММ ММММ МММММ", "янв. январь я"),
        ("46037", "МММ ММММ МММММ", "янв январь я"),
        ("46037", "B1МММ ММММ МММММ", "Jan January January"),
        ("46037", "B2[$-419]ММММ МММ МММММ", "раджаб رجب ر"),
        ("46037", "B2[$-409]МММ ММММ МММММ", "رجب رجب ر"),
        ("0", "B2ДДДД", "الإثنين"),
        ("59", "B2ДДД", "الأربعاء"),
        ("59", "B2ДД.ММ.ГГГГ ДДД", "28.10.1317 الثلاثاء"),
        ("59", "B2[$-419]ДДДД", "вторник"),
    ] {
        assert_eq!(
            text(serial, mask, false),
            Value::text(expected),
            "{serial} {mask}"
        );
    }
}

#[test]
fn short_month_names_in_text_do_not_redefine_the_file_format() {
    for (serial, expected) in [
        ("46037", "янв."),
        ("46068", "февр."),
        ("46096", "март"),
        ("46127", "апр."),
        ("46157", "май"),
        ("46188", "июнь"),
        ("46218", "июль"),
        ("46249", "авг."),
        ("46280", "сент."),
        ("46310", "окт."),
        ("46341", "нояб."),
        ("46371", "дек."),
    ] {
        assert_eq!(
            text(serial, "МММ", false),
            Value::text(expected.trim_end_matches('.')),
            "{serial}"
        );
        assert_eq!(
            text(serial, "[$-419]МММ", false),
            Value::text(expected),
            "{serial}"
        );
    }
    let code = ro_calc::format::FormatCode::parse("mmm", Language::English);
    assert_eq!(
        code.render_on(
            &Value::Number(46068.0),
            Language::Russian,
            false,
            TextPlatform::Mac
        )
        .text,
        "фев"
    );
}

#[test]
fn the_hijri_weekday_limit_does_not_remove_numeric_dates() {
    assert_eq!(
        text("2722365", "B2ДДДД ДД.ММ.ГГГГ", false),
        Value::text("الإثنين 30.12.8999")
    );
    assert_eq!(
        text("2722366", "B2ДДДД ДД.ММ.ГГГГ", false),
        Value::Error(ErrorKind::Value)
    );
    assert_eq!(
        text("2722366", "B2ДД.ММ.ГГГГ ДДДД", false),
        Value::text("01.01.9000 الثلاثاء")
    );
    assert_eq!(
        text("2722366", "B2[$-419]ДДДД", false),
        Value::text("вторник")
    );
}

/// Все 424 результата Excel 16.118 для Mac, с которыми RustOffice расходился
/// 20 декабря 2026 года. Столбец RustOffice в таблице хранит прежний ответ.
#[test]
fn recorded_excel_discrepancies_are_closed() {
    let table = include_str!("../../../docs/compatibility-results/2026-12-20-excel-calendar.tsv");
    let string = |cell: &str| {
        let text = cell
            .strip_prefix("[\"s")
            .and_then(|t| t.strip_suffix("\"]"));
        text.unwrap_or_else(|| panic!("не строка: {cell}"))
            .to_owned()
    };
    let mut count = 0;
    for line in table.lines().skip(1) {
        let cells: Vec<_> = line.split('\t').collect();
        let formula = cells[3].strip_prefix("fx =TEXT(").unwrap();
        let (serial, mask) = formula.split_once(',').unwrap();
        let mask = mask
            .strip_prefix('"')
            .and_then(|m| m.strip_suffix("\")"))
            .unwrap();
        let excel = string(cells[5]);
        assert_ne!(string(cells[4]), excel);
        let found = text(serial, mask, cells[2] == "1904");
        assert_eq!(
            found,
            Value::text(excel),
            "{} {}: {formula}",
            cells[0],
            cells[1]
        );
        count += 1;
    }
    assert_eq!(count, 424);
}

/// Связь номеров не трогает маски, для которых расхождений с Excel не записано.
/// Ожидаемые строки — прежний ответ RustOffice, отдельного прогона Excel нет.
#[test]
fn short_month_after_a_weekday_and_named_locales_stay_independent() {
    for (serial, mask, expected) in [
        ("46383", "B2ДДД Д МММ ГГГГ", "الأحد 18 رجب 1448"),
        ("46383", "B2ДД.ММ.ГГГГ ДДДД", "18.07.1448 الأحد"),
        ("46383", "B2[$-419]ДД ММММ ГГГГ", "18 раджаб 1448"),
        ("46037", "[$-419]ММММ", "январь"),
        ("46037", "[$-FC19]Д ММММ", "15 января"),
    ] {
        assert_eq!(
            text(serial, mask, false),
            Value::text(expected),
            "{serial} {mask}"
        );
    }
}
