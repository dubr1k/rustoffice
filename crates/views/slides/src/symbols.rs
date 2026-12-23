//! Знаки символьных шрифтов. В файле это буквы шрифтов Wingdings и Symbol,
//! которых на другом компьютере может не быть.

/// Рисует ли шрифт вместо букв знаки.
pub(crate) fn is_symbolic(font: &str) -> bool {
    let name = font.to_lowercase();
    name.starts_with("wingdings") || name == "symbol" || name == "webdings"
}

/// Обычный знак вместо буквы символьного шрифта. Число знаков не меняется.
pub(crate) fn plain(font: &str, letter: char) -> char {
    // Word и PowerPoint хранят такие буквы и в частной области Юникода.
    let code = match u32::from(letter) {
        code @ 0xF000..=0xF0FF => code - 0xF000,
        code => code,
    };
    let letter_found = char::from_u32(code).unwrap_or(letter);
    let table = match font.to_lowercase().as_str() {
        "symbol" => SYMBOL,
        "wingdings 2" => WINGDINGS_2,
        "wingdings 3" => WINGDINGS_3,
        "webdings" => WEBDINGS,
        _ => WINGDINGS,
    };
    let mut pairs = table.chars();
    while let (Some(from), Some(to)) = (pairs.next(), pairs.next()) {
        if from == letter_found {
            return to;
        }
    }
    match code {
        0x20 | 0xA0 => ' ',
        // Незнакомый знак всё равно остаётся знаком, а не случайной буквой.
        _ if letter_found.is_alphanumeric() || code >= 0x80 => '•',
        _ => letter_found,
    }
}

/// Пары «буква шрифта, знак».
const WINGDINGS: &str = "!✏\"✂(☎)✆*✉6⌛7⌨8☎A✌B👌C👍D👎E☜F☞G☝H☟J☺K😐L☹M💣N☠O⚐Q✈R☼T❄U✝X✠Y✡Z☪\
l●m❍n■o□q❑r❒s⬧t⬧u◆v❖w⬥x⌧{❀|✿\u{8E}❾\u{9E}·\u{9F}•\u{A0} ¡○¢◉¤◉§▪¨◻ª✦«★¬✶®✹¯✵ÕÕ\
Ø➢Ù➢Ü➲ß←à→á↑â↓ã↖ä↗å↙æ↘ç←è➔é↑ê↓ë↖ì↗í↙î↘ï⇦ð⇨ñ⇧ò⇩ó⬄ô⇳û✗ü✔ý☒þ☑";
const WINGDINGS_2: &str = "O✗P✔Q☒R☑S☒T☒\u{97}•\u{98}●\u{9E}○£□¤☐";
const WINGDINGS_3: &str = "f←g→h↑i↓\"⇄p▲q▼r△s▽t◀u▶v◁w▷}►|◄";
const WEBDINGS: &str = "4▶3◀5▲6▼<■=●a✔r✗c□n●g■";
const SYMBOL: &str = "aαbβcχdδeεfφgγhηiιjϕkκlλmμnνoοpπqθrρsσtτuυvϖwωxξyψzζ\
AΑBΒCΧDΔEΕFΦGΓHΗIΙJϑKΚLΛMΜNΝOΟPΠQΘRΡSΣTΤUΥVςWΩXΞYΨZΖ\
·•¬←\u{AD}↑®→¯↓«↔£≤³≥¹≠»≈±±´×¸÷Ö√¥∞å∑Þ⇒Û⇔Ü⇐°°¶∂Ñ∇Î∈Ï∉Ç∩È∪Ì⊂Í⊆Æ∅\"∀$∃'∋@≅\\∴^⊥ò∫¼…½|";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_symbol_fonts_become_signs() {
        assert_eq!(plain("Wingdings", 'Ø'), '➢');
        assert_eq!(plain("Wingdings", '\u{F0A7}'), '▪');
        assert_eq!(plain("Symbol", '\u{F0B7}'), '•');
        assert_eq!(plain("Symbol", 'a'), 'α');
        assert_eq!(plain("Wingdings", 'і'), '•');
        assert!(is_symbolic("Wingdings 2") && !is_symbolic("Arial"));
        for table in [WINGDINGS, WINGDINGS_2, WINGDINGS_3, WEBDINGS, SYMBOL] {
            assert!(table.chars().count().is_multiple_of(2), "{table}");
        }
    }
}
