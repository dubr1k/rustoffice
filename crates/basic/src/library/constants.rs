//! Постоянные `vb…`.

use crate::value::Value;

const TEXTS: [(&str, &str); 9] = [
    ("vbcr", "\r"),
    ("vbcrlf", "\r\n"),
    ("vbnewline", "\r\n"),
    ("vblf", "\n"),
    ("vbtab", "\t"),
    ("vbback", "\u{8}"),
    ("vbformfeed", "\u{c}"),
    ("vbverticaltab", "\u{b}"),
    ("vbnullchar", "\0"),
];

/// Отсортированы по имени.
const NUMBERS: [(&str, i32); 122] = [
    ("vbabort", 3),
    ("vbabortretryignore", 2),
    ("vbapplicationmodal", 0),
    ("vbarray", 8192),
    ("vbbinarycompare", 0),
    ("vbblack", 0),
    ("vbblue", 0xFF_0000),
    ("vbboolean", 11),
    ("vbbyte", 17),
    ("vbcancel", 2),
    ("vbcritical", 16),
    ("vbcurrency", 6),
    ("vbcyan", 0xFF_FF00),
    ("vbdatabasecompare", 2),
    ("vbdataobject", 13),
    ("vbdate", 7),
    ("vbdecimal", 14),
    ("vbdefaultbutton1", 0),
    ("vbdefaultbutton2", 256),
    ("vbdefaultbutton3", 512),
    ("vbdefaultbutton4", 768),
    ("vbdouble", 5),
    ("vbempty", 0),
    ("vberror", 10),
    ("vbexclamation", 48),
    ("vbfalse", 0),
    ("vbfirstfourdays", 2),
    ("vbfirstfullweek", 3),
    ("vbfirstjan1", 1),
    ("vbformcode", 1),
    ("vbformcontrolmenu", 0),
    ("vbfriday", 6),
    ("vbfromunicode", 128),
    ("vbgeneraldate", 0),
    ("vbget", 2),
    ("vbgreen", 0xFF00),
    ("vbignore", 5),
    ("vbinformation", 64),
    ("vbinteger", 2),
    ("vbkey0", 48),
    ("vbkey1", 49),
    ("vbkey2", 50),
    ("vbkey3", 51),
    ("vbkey4", 52),
    ("vbkey5", 53),
    ("vbkey6", 54),
    ("vbkey7", 55),
    ("vbkey8", 56),
    ("vbkey9", 57),
    ("vbkeya", 65),
    ("vbkeyback", 8),
    ("vbkeyc", 67),
    ("vbkeydelete", 46),
    ("vbkeydown", 40),
    ("vbkeyend", 35),
    ("vbkeyescape", 27),
    ("vbkeyf1", 112),
    ("vbkeyf2", 113),
    ("vbkeyf5", 116),
    ("vbkeyhome", 36),
    ("vbkeyinsert", 45),
    ("vbkeyleft", 37),
    ("vbkeypagedown", 34),
    ("vbkeypageup", 33),
    ("vbkeyreturn", 13),
    ("vbkeyright", 39),
    ("vbkeyspace", 32),
    ("vbkeytab", 9),
    ("vbkeyup", 38),
    ("vblet", 4),
    ("vblong", 3),
    ("vblongdate", 1),
    ("vblonglong", 20),
    ("vblongtime", 3),
    ("vblowercase", 2),
    ("vbmagenta", 0xFF_00FF),
    ("vbmethod", 1),
    ("vbmodal", 1),
    ("vbmodeless", 0),
    ("vbmonday", 2),
    ("vbmsgboxhelpbutton", 16_384),
    ("vbmsgboxright", 524_288),
    ("vbmsgboxrtlreading", 1_048_576),
    ("vbmsgboxsetforeground", 65_536),
    ("vbno", 7),
    ("vbnull", 1),
    ("vbobject", 9),
    ("vbobjecterror", -2_147_221_504),
    ("vbok", 1),
    ("vbokcancel", 1),
    ("vbokonly", 0),
    ("vbpropercase", 3),
    ("vbquestion", 32),
    ("vbred", 0xFF),
    ("vbretry", 4),
    ("vbretrycancel", 5),
    ("vbsaturday", 7),
    ("vbset", 8),
    ("vbshortdate", 2),
    ("vbshorttime", 4),
    ("vbsingle", 4),
    ("vbstring", 8),
    ("vbsunday", 1),
    ("vbsystemmodal", 4096),
    ("vbtextcompare", 1),
    ("vbthursday", 5),
    ("vbtrue", -1),
    ("vbtuesday", 3),
    ("vbunicode", 64),
    ("vbuppercase", 1),
    ("vbusecompareoption", -1),
    ("vbusedefault", -2),
    ("vbuserdefinedtype", 36),
    ("vbusesystem", 0),
    ("vbusesystemdayofweek", 0),
    ("vbvariant", 12),
    ("vbwednesday", 4),
    ("vbwhite", 0xFF_FFFF),
    ("vbyellow", 0xFFFF),
    ("vbyes", 6),
    ("vbyesno", 4),
    ("vbyesnocancel", 3),
];

pub(crate) fn constant(name: &str) -> Option<Value> {
    if !name.starts_with("vb") {
        return None;
    }
    if name == "vbnullstring" {
        return Some(Value::from(""));
    }
    if let Some((_, text)) = TEXTS.iter().find(|(own, _)| *own == name) {
        return Some(Value::from(*text));
    }
    let at = NUMBERS.binary_search_by_key(&name, |(own, _)| own).ok()?;
    Some(Value::Long(NUMBERS[at].1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted_for_the_search() {
        assert!(NUMBERS.is_sorted_by_key(|(name, _)| *name));
    }
}
