//! Формулы одинаково работают на русском и английском языках.

use std::collections::BTreeSet;
use std::path::Path;

use ro_calc::{Cell, Formula, FormulaKind, catalog, is_implemented};
use ro_i18n::Language;

fn formulas() -> Vec<String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let mut output = Vec::new();
    for entry in std::fs::read_dir(folder).expect("каталог случаев") {
        let path = entry.expect("файл").path();
        if path.file_stem().is_some_and(|name| name == "russian") {
            continue;
        }
        let text = std::fs::read_to_string(path).expect("текст");
        output.extend(
            text.lines()
                .filter_map(|line| line.split('\t').find(|field| field.starts_with('=')))
                .map(str::to_owned),
        );
    }
    output
}

fn parse(text: &str, language: Language) -> Formula {
    Formula::parse(text, language, FormulaKind::Dynamic, Cell::new(0, 60))
        .unwrap_or_else(|error| panic!("{text}: {error}"))
}

#[test]
fn lambda_optionality_belongs_to_the_declaration_only() {
    let display = "=LAMBDA(a,[b],IF(ISOMITTED(b),a,a+b))(4)";
    let stored =
        "_xlfn.LAMBDA(_xlpm.a,_xlop.b,IF(_xlfn.ISOMITTED(_xlpm.b),_xlpm.a,_xlpm.a+_xlpm.b))(4)";
    let original = parse(display, Language::English);
    assert_eq!(original.for_file(), stored);
    let read = parse(&format!("={stored}"), Language::English);
    assert_eq!(read.display(Language::English), display);
    // В теле выражения [b] остаётся ссылкой на столбец, а не объявлением.
    let table = parse("=LAMBDA([b],SUM([b])+b)(4)", Language::English);
    assert_eq!(
        table.for_file(),
        "_xlfn.LAMBDA(_xlop.b,SUM([b])+_xlpm.b)(4)"
    );
    let plain = parse("=_xlop.b+1", Language::English);
    assert_eq!(plain.for_file(), "_xlop.b+1");
}

#[test]
fn function_arguments_match_excels_xleta_encoding() {
    for (english, russian, stored) in [
        (
            "BYROW(A1:B2,SUM)",
            "BYROW(A1:B2;СУММ)",
            "_xlfn.BYROW(A1:B2,_xleta.SUM)",
        ),
        (
            "GROUPBY(A1:A4,B1:B4,PERCENTOF,,0)",
            "ГРУПППО(A1:A4;B1:B4;ПРОЦЕНТ;;0)",
            "_xlfn.GROUPBY(A1:A4,B1:B4,_xleta.PERCENTOF,,0)",
        ),
        (
            "PIVOTBY(A1:A4,C1:C4,B1:B4,SUM)",
            "СВОДПО(A1:A4;C1:C4;B1:B4;СУММ)",
            "_xlfn.PIVOTBY(A1:A4,C1:C4,B1:B4,_xleta.SUM)",
        ),
        (
            "LET(f,SUM,f(1,2))",
            "LET(f;СУММ;f(1;2))",
            "_xlfn.LET(_xlpm.f,_xleta.SUM,_xlpm.f(1,2))",
        ),
        (
            "GROUPBY(A1:A4,B1:B4,HSTACK(SUM,MAX))",
            "ГРУПППО(A1:A4;B1:B4;ГСТОЛБИК(СУММ;МАКС))",
            "_xlfn.GROUPBY(A1:A4,B1:B4,_xlfn.HSTACK(_xleta.SUM,_xleta.MAX))",
        ),
    ] {
        for (text, language) in [
            (english, Language::English),
            (russian, Language::Russian),
            (stored, Language::English),
        ] {
            let f = parse(&format!("={text}"), language);
            assert_eq!(f.for_file(), stored);
            assert_eq!(f.display(Language::Russian), format!("={russian}"));
            assert_eq!(f.display(Language::English), format!("={english}"));
        }
    }
}

#[test]
fn names_in_scope_are_not_replaced_by_functions() {
    for (text, expected) in [
        (
            "=LET(total,SUM(A1:B2),total)",
            "_xlfn.LET(_xlpm.total,SUM(A1:B2),_xlpm.total)",
        ),
        ("=BYROW(A1:B2,MyTotal)", "_xlfn.BYROW(A1:B2,MyTotal)"),
        (
            "=LET(SUM,LAMBDA(x,MAX(x)),BYROW(A1:B2,SUM))",
            "_xlfn.LET(_xlpm.SUM,_xlfn.LAMBDA(_xlpm.x,MAX(_xlpm.x)),_xlfn.BYROW(A1:B2,_xlpm.SUM))",
        ),
        ("=BYROW(A1:B2,Sheet1!SUM)", "_xlfn.BYROW(A1:B2,Sheet1!SUM)"),
        ("=SUM+1", "SUM+1"),
    ] {
        assert_eq!(parse(text, Language::English).for_file(), expected);
    }
}

#[test]
fn every_formula_survives_translation() {
    for text in formulas() {
        let english = parse(&text, Language::English);
        let shown = english.display(Language::Russian);
        let russian = parse(&shown, Language::Russian);
        assert_eq!(russian.for_file(), english.for_file(), "{text} → {shown}");
        assert_eq!(russian.display(Language::Russian), shown);
        let again = parse(&russian.display(Language::English), Language::English);
        assert_eq!(again.for_file(), english.for_file(), "{text}");
    }
}

#[test]
fn excel_mac_names_accept_previous_spellings() {
    for (name, shown, old) in [
        ("DBCS", "БДЦС", "DBCS"),
        ("FORECAST.ETS", "FORECAST.ETS", "ПРЕДСКАЗ.ETS"),
        (
            "FORECAST.ETS.CONFINT",
            "FORECAST.ETS.CONFINT",
            "ПРЕДСКАЗ.ETS.ДОВИНТЕРВАЛ",
        ),
        (
            "FORECAST.ETS.SEASONALITY",
            "FORECAST.ETS.SEASONALITY",
            "ПРЕДСКАЗ.ETS.СЕЗОННОСТЬ",
        ),
        (
            "FORECAST.ETS.STAT",
            "FORECAST.ETS.STAT",
            "ПРЕДСКАЗ.ETS.СТАТ",
        ),
        ("FORECAST.LINEAR", "FORECAST.LINEAR", "ПРЕДСКАЗ.ЛИНЕЙН"),
        ("ISOMITTED", "ПРОПУЩЕНО", "ISOMITTED"),
        ("TRIMRANGE", "УРЕЗДИАПАЗОН", "TRIMRANGE"),
    ] {
        assert_eq!(catalog::find(name).unwrap().russian, shown);
        assert_eq!(catalog::by_russian_name(old).unwrap().name, name);
    }
    let formula = parse("=БДЦС(\"AB 1\")", Language::Russian);
    assert_eq!(formula.for_file(), "DBCS(\"AB 1\")");
    assert_eq!(
        parse("=ПРЕДСКАЗ.ЛИНЕЙН(7;A1:A6;B1:B6)", Language::Russian).display(Language::Russian),
        "=FORECAST.LINEAR(7;A1:A6;B1:B6)"
    );
}

#[test]
fn every_function_has_both_names() {
    for entry in catalog::entries() {
        assert!(
            !entry.russian.is_empty(),
            "{} без русского имени",
            entry.name
        );
        assert_eq!(
            catalog::by_russian_name(entry.russian).map(|found| found.name),
            Some(entry.name)
        );
        for alias in entry.aliases.split('|').filter(|alias| !alias.is_empty()) {
            assert_eq!(
                catalog::by_russian_name(alias).map(|found| found.name),
                Some(entry.name)
            );
        }
    }
}

/// Функция без проверенного результата не должна считаться готовой.
#[test]
fn every_implemented_function_has_a_case() {
    let all = formulas().join("\n");
    let mut names = BTreeSet::new();
    let mut name = String::new();
    for symbol in all.chars().chain(['\n']) {
        if symbol.is_ascii_alphanumeric() || symbol == '.' || symbol == '_' {
            name.push(symbol);
        } else {
            names.insert(std::mem::take(&mut name));
        }
    }
    let missing: Vec<&str> = catalog::entries()
        .iter()
        .map(|entry| entry.name)
        .filter(|name| is_implemented(name) && !names.contains(*name))
        .collect();
    assert!(missing.is_empty(), "нет случаев для: {missing:?}");
}

/// Каждая функция реестра либо вычисляется, либо имеет названную причину.
#[test]
fn every_gap_is_explained() {
    for entry in catalog::entries() {
        assert_eq!(
            is_implemented(entry.name),
            catalog::gap(entry.name).is_none(),
            "{}: реализация и перечень пробелов расходятся",
            entry.name
        );
    }
}

#[test]
fn formula_literals_keep_fifteen_significant_digits_without_rounding() {
    for (en, ru, stored) in [
        ("=9007199254740991", "=9007199254740991", "9007199254740990"),
        (
            "=12345678901234.59",
            "=12345678901234,59",
            "12345678901234.5",
        ),
        (
            "=1.234567890123459E-8",
            "=1,234567890123459E-8",
            "1.23456789012345E-08",
        ),
        (
            "=0.001234567890123459",
            "=0,001234567890123459",
            "0.00123456789012345",
        ),
    ] {
        for (text, language) in [(en, Language::English), (ru, Language::Russian)] {
            let formula = parse(text, language);
            assert_eq!(formula.for_file(), stored);
            assert_eq!(parse(stored, Language::English), formula);
        }
    }
}
