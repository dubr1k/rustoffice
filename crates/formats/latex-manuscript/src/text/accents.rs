//! Буквы со знаками над ними и под ними.

/// Знак и пары букв: простая и та же со знаком.
const LETTERS: [(char, &str); 15] = [
    (
        '\u{301}',
        "AÁaáCĆcćEÉeéGǴgǵIÍiíKḰkḱLĹlĺMḾmḿNŃnńOÓoóPṔpṕRŔrŕSŚsśUÚuúWẂwẃYÝyýZŹzźГЃгѓКЌкќ",
    ),
    ('\u{300}', "AÀaàEÈeèIÌiìNǸnǹOÒoòUÙuùWẀwẁYỲyỳЕЀеѐИЍиѝ"),
    (
        '\u{302}',
        "AÂaâCĈcĉEÊeêGĜgĝHĤhĥIÎiîJĴjĵOÔoôSŜsŝUÛuûWŴwŵYŶyŷZẐzẑ",
    ),
    ('\u{303}', "AÃaãEẼeẽIĨiĩNÑnñOÕoõUŨuũVṼvṽYỸyỹ"),
    (
        '\u{308}',
        "AÄaäEËeëHḦhḧIÏiïOÖoötẗUÜuüWẄwẅXẌxẍYŸyÿАӒаӓЕЁеёЖӜжӝИӤиӥОӦоӧУӰуӱЭӬэӭЫӸыӹІЇії",
    ),
    ('\u{304}', "AĀaāEĒeēGḠgḡIĪiīOŌoōUŪuūYȲyȳИӢиӣУӮуӯ"),
    (
        '\u{307}',
        "AȦaȧBḂbḃCĊcċDḊdḋEĖeėFḞfḟGĠgġHḢhḣIİMṀmṁNṄnṅOȮoȯPṖpṗRṘrṙSṠsṡTṪtṫWẆwẇXẊxẋYẎyẏZŻzż",
    ),
    ('\u{306}', "AĂaăEĔeĕGĞgğIĬiĭOŎoŏUŬuŭАӐаӑЕӖеӗЖӁжӂИЙийУЎуў"),
    (
        '\u{30C}',
        "AǍaǎCČcčDĎdďEĚeěGǦgǧHȞhȟIǏiǐjǰKǨkǩLĽlľNŇnňOǑoǒRŘrřSŠsšTŤtťUǓuǔZŽzž",
    ),
    ('\u{30B}', "OŐoőUŰuűУӲуӳ"),
    ('\u{30A}', "AÅaåUŮuůwẘyẙ"),
    ('\u{327}', "CÇcçDḐdḑEȨeȩGĢgģHḨhḩKĶkķLĻlļNŅnņRŖrŗSŞsşTŢtţ"),
    ('\u{328}', "AĄaąEĘeęIĮiįOǪoǫUŲuų"),
    (
        '\u{323}',
        "AẠaạBḄbḅDḌdḍEẸeẹHḤhḥIỊiịKḲkḳLḶlḷMṂmṃNṆnṇOỌoọRṚrṛSṢsṣTṬtṭUỤuụVṾvṿWẈwẉYỴyỵZẒzẓ",
    ),
    ('\u{331}', "BḆbḇDḎdḏhẖKḴkḵLḺlḻNṈnṉRṞrṟTṮtṯZẔzẕ"),
];

/// Комбинируемый знак по имени команды.
pub(super) fn mark(name: &str) -> Option<char> {
    Some(match name {
        "'" => '\u{301}',
        "`" => '\u{300}',
        "^" => '\u{302}',
        "~" => '\u{303}',
        "\"" => '\u{308}',
        "=" => '\u{304}',
        "." => '\u{307}',
        "u" => '\u{306}',
        "v" => '\u{30C}',
        "H" => '\u{30B}',
        "r" => '\u{30A}',
        "c" => '\u{327}',
        "k" => '\u{328}',
        "d" => '\u{323}',
        "b" => '\u{331}',
        "t" => '\u{361}',
        _ => return None,
    })
}

/// Ставит знак на первую букву текста.
pub(super) fn accented(text: &str, mark: char) -> String {
    let mut symbols = text.chars();
    let base = match symbols.next() {
        // Без точки: место занимает другой знак.
        Some('ı') => 'i',
        Some('ȷ') => 'j',
        Some(base) => base,
        None => return String::new(),
    };
    let table = LETTERS.iter().find(|(own, _)| *own == mark);
    let pairs: Vec<char> = table.map_or("", |(_, pairs)| pairs).chars().collect();
    let found = pairs.as_chunks::<2>().0.iter().find(|pair| pair[0] == base);
    let mut output = String::new();
    match found {
        Some(pair) => output.push(pair[1]),
        None => output.extend([base, mark]),
    }
    output.extend(symbols);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_composed_when_possible() {
        assert_eq!(accented("e", '\u{301}'), "é");
        assert_eq!(accented("ı", '\u{308}'), "ï");
        assert_eq!(accented("q", '\u{301}'), "q\u{301}");
        assert_eq!(accented("и", '\u{306}'), "й");
    }
}
