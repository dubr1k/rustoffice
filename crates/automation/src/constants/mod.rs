//! Постоянные библиотек Office: `xlUp`, `wdStory`, `ppLayoutText`, `msoTrue`.
//! Доступны все, какая бы программа ни открыла документ: код часто держит их
//! вперемешку.

mod excel;
mod office;
mod power_point;
mod word;

/// Значение по имени строчными буквами.
pub(crate) fn find(name: &str) -> Option<i32> {
    let table = match name.get(..2)? {
        "xl" => excel::TABLE,
        "wd" => word::TABLE,
        "pp" => power_point::TABLE,
        "ms" => office::TABLE,
        _ => return None,
    };
    let at = table.binary_search_by(|(known, _)| known.cmp(&name)).ok()?;
    Some(table[at].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_sorted_for_the_search() {
        for table in [excel::TABLE, word::TABLE, power_point::TABLE, office::TABLE] {
            assert!(table.is_sorted_by(|one, two| one.0 < two.0));
        }
        assert_eq!(find("xlup"), Some(-4162));
        assert_eq!(find("wdstory"), Some(6));
        assert_eq!(find("msotrue"), Some(-1));
        assert_eq!(find("xlunknown"), None);
    }
}
