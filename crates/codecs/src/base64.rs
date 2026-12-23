//! Base64 для двоичных данных внутри текстовых форматов.

const SYMBOLS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode(data: &[u8], output: &mut String) {
    output.reserve(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let byte = |at: usize| u32::from(chunk.get(at).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for at in 0..4 {
            if at > chunk.len() {
                output.push('=');
            } else {
                let index = (bits >> (18 - 6 * at)) & 63;
                output.push(char::from(SYMBOLS[index as usize]));
            }
        }
    }
}

/// `None` — это не Base64.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0_u32, 0);
    for symbol in text.bytes().filter(|byte| !byte.is_ascii_whitespace()) {
        let value = match symbol {
            b'A'..=b'Z' => symbol - b'A',
            b'a'..=b'z' => symbol - b'a' + 26,
            b'0'..=b'9' => symbol - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            output.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_survives_the_round_trip() {
        for data in [&b""[..], b"a", b"ab", b"abc", &[0, 255, 16, 7]] {
            let mut text = String::new();
            encode(data, &mut text);
            assert_eq!(decode(&text).as_deref(), Some(data));
        }
        assert_eq!(decode("YW Jj"), Some(b"abc".to_vec()));
        assert_eq!(decode("Y?"), None);
    }
}
