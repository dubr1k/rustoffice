//! Строки и перечни строк.

use ro_codecs::bytes::Bytes;
use ro_codecs::charset::Charset;

/// Строка с длиной впереди.
pub fn counted(input: &mut Bytes) -> Option<String> {
    let count = usize::from(input.u16()?);
    input.utf16(count)
}

/// Перечень строк. Вторым стоят данные, приписанные к каждой.
pub fn table(data: &[u8]) -> Vec<(String, &[u8])> {
    let mut output = Vec::new();
    let _ = fill(Bytes::new(data), &mut output);
    output
}

fn fill<'a>(mut input: Bytes<'a>, output: &mut Vec<(String, &'a [u8])>) -> Option<()> {
    let mut count = input.u16()?;
    let is_wide = count == 0xFFFF;
    if is_wide {
        count = input.u16()?;
    }
    let extra = usize::from(input.u16()?);
    let charset = Charset::by_code_page(1252);
    for _ in 0..count {
        let text = if is_wide {
            counted(&mut input)?
        } else {
            let size = usize::from(input.u8()?);
            let data = input.take(size)?;
            charset.map_or_else(String::new, |own| own.decode(data).0.into_owned())
        };
        output.push((text, input.take(extra)?));
    }
    Some(())
}

/// Имена шрифтов по порядку номеров.
pub fn fonts(data: &[u8]) -> Vec<String> {
    let mut input = Bytes::new(data);
    let mut output = Vec::new();
    let Some(count) = input.u16() else {
        return output;
    };
    input.skip(2);
    for _ in 0..count {
        let Some(own) = input.u8().and_then(|size| input.take(usize::from(size))) else {
            break;
        };
        // Перед именем описание начертания для подбора замены.
        let name = own.get(39..).map(|name| {
            let mut name = Bytes::new(name);
            let units: Vec<u16> = std::iter::from_fn(|| name.u16())
                .take_while(|unit| *unit != 0)
                .collect();
            String::from_utf16_lossy(&units)
        });
        output.push(name.unwrap_or_default());
    }
    output
}
