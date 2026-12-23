//! Имена шрифтов. iWork хранит имя PostScript, где начертание приписано к
//! семейству: `HelveticaNeue-BoldItalic`.

/// Семейство и начертание, которое следует из имени.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

/// Семейства, которые не получаются вставкой пробелов между словами.
const FAMILIES: [(&str, &str); 30] = [
    ("AppleGothic", "AppleGothic"),
    ("AppleMyungjo", "AppleMyungjo"),
    ("AppleSDGothicNeo", "Apple SD Gothic Neo"),
    ("ArialMT", "Arial"),
    ("ArialRoundedMTBold", "Arial Rounded MT Bold"),
    ("BodoniSvtyTwoITCTT", "Bodoni 72"),
    ("BodoniSvtyTwoOSITCTT", "Bodoni 72 Oldstyle"),
    ("BodoniSvtyTwoSCITCTT", "Bodoni 72 Smallcaps"),
    ("BradleyHandITCTT", "Bradley Hand"),
    ("CourierNewPS", "Courier New"),
    ("CourierNewPSMT", "Courier New"),
    ("DINAlternate", "DIN Alternate"),
    ("DINCondensed", "DIN Condensed"),
    ("HiraMinProN", "Hiragino Mincho ProN"),
    ("PTMono", "PT Mono"),
    ("PTSans", "PT Sans"),
    ("PTSerif", "PT Serif"),
    ("PingFangHK", "PingFang HK"),
    ("PingFangSC", "PingFang SC"),
    ("PingFangTC", "PingFang TC"),
    ("STHeitiSC", "Heiti SC"),
    ("STHeitiTC", "Heiti TC"),
    ("STIXTwoText", "STIX Two Text"),
    ("SignPainter", "SignPainter"),
    ("TimesNewRomanPS", "Times New Roman"),
    ("TimesNewRomanPSMT", "Times New Roman"),
    ("Trebuchet", "Trebuchet MS"),
    ("TrebuchetMS", "Trebuchet MS"),
    ("Wingdings2", "Wingdings 2"),
    ("Wingdings3", "Wingdings 3"),
];

/// Разбирает имя PostScript.
pub fn face(name: &str) -> Face {
    let (base, style) = name.split_once('-').unwrap_or((name, ""));
    let has = |words: &[&str]| words.iter().any(|word| style.contains(word));
    let bold = has(&["Bold", "Black", "Heavy", "Demi"]);
    let italic = has(&["Italic", "Oblique", "Inclined", "Ital"]) || style == "It";
    // Тонкие и узкие начертания в Office — отдельные семейства, но без них
    // текст показывается обычным, а не чужим шрифтом.
    let known = FAMILIES.iter().find(|(known, _)| *known == base);
    let family = match known {
        Some((_, family)) => (*family).to_owned(),
        // Имя с пробелом уже записано для людей, точка есть у системных.
        None if base.contains([' ', '.']) => base.to_owned(),
        None => spaced(base),
    };
    Face {
        family,
        bold,
        italic,
    }
}

/// `HelveticaNeue` → `Helvetica Neue`.
fn spaced(name: &str) -> String {
    let mut output = String::with_capacity(name.len() + 4);
    let mut last = ' ';
    for symbol in name.chars() {
        if symbol.is_uppercase() && last.is_lowercase() {
            output.push(' ');
        }
        output.push(symbol);
        last = symbol;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postscript_names_become_families() {
        let own = |name: &str| {
            let own = face(name);
            (own.family, own.bold, own.italic)
        };
        let expected = |family: &str, bold, italic| (family.to_owned(), bold, italic);
        assert_eq!(
            own("HelveticaNeue-BoldItalic"),
            expected("Helvetica Neue", true, true)
        );
        assert_eq!(
            own("TimesNewRomanPS-ItalicMT"),
            expected("Times New Roman", false, true)
        );
        assert_eq!(own("ArialMT"), expected("Arial", false, false));
        assert_eq!(own("PT Sans"), expected("PT Sans", false, false));
        assert_eq!(own("Georgia"), expected("Georgia", false, false));
    }
}
