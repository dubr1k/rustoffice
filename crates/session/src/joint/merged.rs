/// Сводит два набора, которые изменили из одного исходного. Элементы узнаются
/// по ключу: свои добавления, замены и удаления ложатся поверх чужих.
/// Второе значение — элемент изменили обе стороны, осталось своё.
pub fn merged<T, K>(base: &[T], own: &[T], other: &[T], key: impl Fn(&T) -> K) -> (Vec<T>, bool)
where
    T: Clone + PartialEq,
    K: PartialEq,
{
    let find = |all: &'_ [T], wanted: &K| all.iter().position(|item| key(item) == *wanted);
    let mut has_clash = false;
    let mut output: Vec<T> = Vec::with_capacity(other.len().max(own.len()));
    for theirs in other {
        let name = key(theirs);
        let was = find(base, &name).map(|at| &base[at]);
        match (find(own, &name).map(|at| &own[at]), was) {
            // Мы не трогали: остаётся чужое.
            (Some(mine), Some(was)) if mine == was => output.push(theirs.clone()),
            (Some(mine), was) => {
                has_clash |= was != Some(theirs) && mine != theirs;
                output.push(mine.clone());
            }
            // Мы удалили. Чужая правка удалённого пропадает.
            (None, Some(was)) => has_clash |= was != theirs,
            (None, None) => output.push(theirs.clone()),
        }
    }
    for (at, mine) in own.iter().enumerate() {
        let name = key(mine);
        if find(other, &name).is_some() {
            continue;
        }
        match find(base, &name) {
            // Удалила другая сторона, а мы не меняли.
            Some(was) if base[was] == *mine => {}
            was => {
                has_clash |= was.is_some();
                // Добавленное встаёт за своим прежним соседом.
                let before = at.checked_sub(1).map(|at| key(&own[at]));
                let place = before.and_then(|name| find(&output, &name));
                let place = match (at, place) {
                    (0, _) => 0,
                    (_, Some(place)) => place + 1,
                    _ => output.len(),
                };
                output.insert(place, mine.clone());
            }
        }
    }
    (output, has_clash)
}

/// То же для одного значения.
pub fn merged_value<T: PartialEq + Clone>(base: &T, own: &T, other: &T) -> (T, bool) {
    if own == base {
        return (other.clone(), false);
    }
    (own.clone(), other != base && other != own)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additions_of_both_sides_stay() {
        let key = |own: &(u32, char)| own.0;
        let base = [(1, 'a'), (2, 'b'), (3, 'c')];
        let own = [(1, 'a'), (4, 'd'), (2, 'B'), (3, 'c')];
        let other = [(1, 'A'), (2, 'b'), (5, 'e')];
        let (all, has_clash) = merged(&base, &own, &other, key);
        assert_eq!(all, [(1, 'A'), (4, 'd'), (2, 'B'), (5, 'e')]);
        assert!(!has_clash);
        let (all, has_clash) = merged(&base, &[(1, 'x')], &other, key);
        assert_eq!(all, [(1, 'x'), (5, 'e')]);
        assert!(has_clash);
    }
}
