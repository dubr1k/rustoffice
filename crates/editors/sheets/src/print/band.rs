//! Колонтитул листа в записи Excel: `&L`, `&C` и `&R` начинают части, другие
//! коды подставляют номер страницы, дату и имена или меняют шрифт.

/// Что подставляется в колонтитул.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BandFields {
    pub page: usize,
    pub pages: usize,
    pub sheet: String,
    pub file: String,
    pub folder: String,
    pub date: String,
    pub time: String,
}

/// Кусок текста одного вида.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandRun {
    pub text: String,
    /// Кегль в пунктах.
    pub size: u32,
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_underlined: bool,
    pub color: Option<[u8; 3]>,
}

const PLAIN: BandRun = BandRun {
    text: String::new(),
    size: 10,
    is_bold: false,
    is_italic: false,
    is_underlined: false,
    color: None,
};

/// Левая, средняя и правая части. Незнакомый код пропускается.
pub fn band_sections(code: &str, fields: &BandFields) -> [Vec<BandRun>; 3] {
    let mut output: [Vec<BandRun>; 3] = Default::default();
    // Текст до первого кода части стоит в середине.
    let (mut part, mut look) = (1, PLAIN);
    let mut symbols = code.chars().peekable();
    let mut put = |part: usize, look: &BandRun, text: &str| {
        let runs: &mut Vec<BandRun> = &mut output[part];
        let known = runs.last_mut().filter(|known| {
            BandRun {
                text: String::new(),
                ..(**known).clone()
            } == *look
        });
        match known {
            Some(known) => known.text.push_str(text),
            None => runs.push(BandRun {
                text: text.to_owned(),
                ..look.clone()
            }),
        }
    };
    while let Some(symbol) = symbols.next() {
        if symbol != '&' {
            put(part, &look, symbol.encode_utf8(&mut [0; 4]));
            continue;
        }
        let Some(code) = symbols.next() else { break };
        match code {
            'L' | 'C' | 'R' => {
                part = match code {
                    'L' => 0,
                    'C' => 1,
                    _ => 2,
                };
                look = PLAIN;
            }
            '&' => put(part, &look, "&"),
            'P' => put(part, &look, &fields.page.to_string()),
            'N' => put(part, &look, &fields.pages.to_string()),
            'D' => put(part, &look, &fields.date),
            'T' => put(part, &look, &fields.time),
            'A' => put(part, &look, &fields.sheet),
            'F' => put(part, &look, &fields.file),
            'Z' => put(part, &look, &fields.folder),
            'B' => look.is_bold ^= true,
            'I' => look.is_italic ^= true,
            'U' | 'E' => look.is_underlined ^= true,
            '"' => {
                // Шрифт и начертание через запятую: &"Arial,Bold Italic".
                let name: String = symbols.by_ref().take_while(|own| *own != '"').collect();
                let style = name.split_once(',').map_or("", |(_, style)| style);
                let style = style.to_lowercase();
                look.is_bold = style.contains("bold") || style.contains("полужирн");
                look.is_italic = style.contains("italic") || style.contains("курсив");
            }
            'K' => {
                let own: String = symbols.clone().take(6).collect();
                let is_hex = own.len() == 6 && own.bytes().all(|byte| byte.is_ascii_hexdigit());
                let value = u32::from_str_radix(&own, 16).ok().filter(|_| is_hex);
                look.color = value.map(|value| {
                    let [_, red, green, blue] = value.to_be_bytes();
                    [red, green, blue]
                });
                // Запись цвета темы, например `01+000`, занимает столько же.
                symbols.by_ref().take(6).for_each(drop);
            }
            digit if digit.is_ascii_digit() => {
                let mut size = digit.to_digit(10).unwrap_or(0);
                while let Some(next) = symbols.peek().and_then(|next| next.to_digit(10)) {
                    symbols.next();
                    size = (size * 10 + next).min(409);
                }
                look.size = size.max(1);
            }
            _ => {}
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_replaced() {
        let fields = BandFields {
            page: 2,
            pages: 5,
            sheet: "Итоги".into(),
            ..BandFields::default()
        };
        let [left, center, right] =
            band_sections("Черновик&L&\"Arial,Bold\"&14&A&R&P из &N&&", &fields);
        assert_eq!(center[0].text, "Черновик");
        assert_eq!((left[0].text.as_str(), left[0].size), ("Итоги", 14));
        assert!(left[0].is_bold);
        assert_eq!(right.len(), 1);
        assert_eq!(right[0].text, "2 из 5&");
    }
}
