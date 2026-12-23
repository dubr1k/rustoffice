//! Поток `PROJECT`: виды модулей и защита.

use ro_codecs::charset::Charset;
use ro_macros::{ModuleKind, Protection};

#[derive(Default)]
pub struct Settings {
    /// Имя модуля и его вид.
    pub kinds: Vec<(String, ModuleKind)>,
    pub protection: Protection,
}

impl Settings {
    pub fn read(data: &[u8], charset: Charset) -> Self {
        let mut settings = Self::default();
        let text = charset.decode(data).0;
        for line in text.lines() {
            // Дальше идут сведения об окнах редактора.
            if line.starts_with('[') {
                break;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"');
            let mut add = |kind| {
                let name = value.split('/').next().unwrap_or_default();
                settings.kinds.push((name.to_owned(), kind));
            };
            match key.trim() {
                "Document" => add(ModuleKind::Document),
                "Module" => add(ModuleKind::Procedural),
                "Class" => add(ModuleKind::Class),
                "BaseClass" => add(ModuleKind::Form),
                "CMG" => {
                    let state = reveal(value).unwrap_or_default();
                    // Защитил пользователь или сама программа.
                    let bits = state.first().copied().unwrap_or_default();
                    settings.protection.is_locked |= bits & 0b11 != 0;
                }
                "DPB" => {
                    // Без пароля здесь единственный нулевой байт.
                    let secret = reveal(value).unwrap_or_default();
                    settings.protection.is_locked |= secret.len() > 1;
                }
                "GC" => {
                    let shown = reveal(value).unwrap_or_default();
                    settings.protection.is_hidden = shown.first() == Some(&0);
                }
                _ => {}
            }
        }
        settings
    }

    pub fn kind(&self, name: &str) -> Option<ModuleKind> {
        let wanted = name.to_lowercase();
        let mut kinds = self.kinds.iter();
        let known = kinds.find(|(name, _)| name.to_lowercase() == wanted);
        known.map(|(_, kind)| *kind)
    }
}

/// Снимает маскировку MS-OVBA 2.4.3. Ключ лежит рядом с данными, это не
/// шифрование. Сам пароль не восстанавливается: нужен только его признак.
fn reveal(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text
        .chars()
        .map(|digit| digit.to_digit(16).and_then(|own| u8::try_from(own).ok()))
        .collect();
    let digits = digits?;
    let (pairs, _) = digits.as_chunks::<2>();
    let mut bytes = pairs.iter().map(|[high, low]| high << 4 | low);
    let (seed, version, key) = (bytes.next()?, bytes.next()?, bytes.next()?);
    if seed ^ version != 2 {
        return None;
    }
    let (mut plain, mut last, mut before) = (seed ^ key, key, version);
    let mut next = || -> Option<u8> {
        let hidden = bytes.next()?;
        let open = hidden ^ before.wrapping_add(plain);
        (before, last, plain) = (last, hidden, open);
        Some(open)
    };
    for _ in 0..(seed & 6) / 2 {
        next()?;
    }
    let size = u32::from_le_bytes([next()?, next()?, next()?, next()?]);
    // Настоящие значения короче сотни байтов.
    (0..size.min(1024)).map(|_| next()).collect()
}
