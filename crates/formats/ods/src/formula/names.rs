//! Имена функций OpenFormula и Excel.

/// Старые функции распределений: в OpenFormula под коротким именем живёт
/// другая функция или её нет вовсе.
const LEGACY: [&str; 10] = [
    "CHIDIST",
    "CHIINV",
    "CHITEST",
    "FDIST",
    "FINV",
    "NORMSDIST",
    "NORMSINV",
    "TDIST",
    "CEILING",
    "FLOOR",
];

/// Функции новее Excel 2007, которые есть в самом стандарте.
const STANDARD: [&str; 33] = [
    "ACOT",
    "ACOTH",
    "ARABIC",
    "BASE",
    "BITAND",
    "BITLSHIFT",
    "BITOR",
    "BITRSHIFT",
    "BITXOR",
    "COMBINA",
    "COT",
    "COTH",
    "CSC",
    "CSCH",
    "DAYS",
    "DECIMAL",
    "GAMMA",
    "GAUSS",
    "IFNA",
    "ISFORMULA",
    "ISOWEEKNUM",
    "MUNIT",
    "NUMBERVALUE",
    "PDURATION",
    "PERMUTATIONA",
    "PHI",
    "RRI",
    "SEC",
    "SECH",
    "SHEET",
    "SHEETS",
    "UNICHAR",
    "UNICODE",
];

/// Функции прежних версий Excel, которым LibreOffice всё равно ставит
/// приставку Microsoft.
const FOREIGN: [&str; 1] = ["BAHTTEXT"];

const MICROSOFT: &str = "COM.MICROSOFT.";

/// Имя для OpenFormula.
pub(super) fn to_open(name: &str) -> String {
    match name {
        "CEILING" | "FLOOR" => return format!("{MICROSOFT}{name}"),
        "FORMULATEXT" => return "FORMULA".to_owned(),
        "BINOM.DIST.RANGE" => return "B".to_owned(),
        "SKEW.P" => return "SKEWP".to_owned(),
        "XOR" => return name.to_owned(),
        _ => {}
    }
    if LEGACY.contains(&name) {
        return format!("LEGACY.{name}");
    }
    let entry = ro_calc::catalog::find(name);
    let is_new = entry.is_some_and(|entry| entry.file_name.starts_with("_xlfn."));
    let is_late = is_new && !STANDARD.contains(&name);
    match is_late || FOREIGN.contains(&name) {
        true => format!("{MICROSOFT}{name}"),
        false => name.to_owned(),
    }
}

/// Имя для Excel.
pub(super) fn to_excel(name: &str) -> String {
    let name = name.to_uppercase();
    for prefix in [MICROSOFT, "LEGACY.", "_XLFN._XLWS.", "_XLFN."] {
        if let Some(own) = name.strip_prefix(prefix) {
            return own.to_owned();
        }
    }
    let own = match name.as_str() {
        "FORMULA" => "FORMULATEXT",
        "B" | "BINOM.DIST.RANGE" => "BINOM.DIST.RANGE",
        "SKEWP" => "SKEW.P",
        // У этих функций стандарта другой набор аргументов, чем у
        // одноимённых функций Excel.
        "CEILING" => "CEILING.MATH",
        "FLOOR" => "FLOOR.MATH",
        "FDIST" => "F.DIST",
        "FINV" => "F.INV",
        "CHISQDIST" => "CHISQ.DIST",
        "CHISQINV" => "CHISQ.INV",
        "ORG.OPENOFFICE.ERRORTYPE" | "ERRORTYPE" => "ERROR.TYPE",
        "ORG.LIBREOFFICE.RAND.NV" => "RAND",
        "ORG.LIBREOFFICE.RANDBETWEEN.NV" => "RANDBETWEEN",
        _ => return name,
    };
    own.to_owned()
}

/// Сколько аргументов у функции стандарта, если последний, «накопительно»,
/// пропущен. В Excel он обязателен.
pub(super) fn cumulative(name: &str) -> Option<usize> {
    match name {
        "FDIST" => Some(3),
        "CHISQDIST" => Some(2),
        _ => None,
    }
}
