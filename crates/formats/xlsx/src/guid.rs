//! Идентификаторы новых записей. Они вычисляются из содержимого: повторная
//! запись той же книги даёт тот же файл.

/// Идентификатор, которого нет среди занятых.
pub(crate) fn free(seed: &str, taken: &[String]) -> String {
    (0u32..)
        .map(|attempt| from_seed(&format!("{attempt}/{seed}")))
        .find(|id| !taken.iter().any(|known| known.eq_ignore_ascii_case(id)))
        .unwrap_or_default()
}

/// FNV-1a на 128 бит, записанный как GUID версии 4.
fn from_seed(seed: &str) -> String {
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for byte in seed.bytes() {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    let hash = hash & !(0xf << 76) | (0x4 << 76);
    let hash = hash & !(0x3 << 62) | (0x2 << 62);
    let text = format!("{hash:032X}");
    let (a, b, c, d, e) = (
        &text[..8],
        &text[8..12],
        &text[12..16],
        &text[16..20],
        &text[20..],
    );
    format!("{{{a}-{b}-{c}-{d}-{e}}}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_repeat_and_do_not_collide() {
        let first = free("A1", &[]);
        assert_eq!(first, free("A1", &[]));
        assert_eq!((first.len(), &first[15..16]), (38, "4"));
        assert_ne!(first, free("A1", std::slice::from_ref(&first)));
    }
}
