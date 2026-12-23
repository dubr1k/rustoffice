//! Правка заголовка не меняет остальные байты файла.

use ro_codecs::Limits;
use ro_markdown::MarkdownSession;
use ro_markdown_format::{Encoding, MarkdownError, MarkdownFile};

const SAMPLE: &str = "---\r\ntitle: Отчёт\r\n---\r\n# Итоги июня\r\n\r\n- [ ] план\r\n  - [x] факт\r\n\r\n\
| Месяц | Сумма |\r\n|:--|--:|\r\n| Июнь | 50 |\r\n\r\n```rust\r\nlet x = 1;\r\n```\r\n\r\n[сайт](https://example.com \"t\")  \r\n$a^2$\r\n\r\n\r\n";

fn encodings() -> [(Encoding, Vec<u8>); 4] {
    let wide = |convert: fn(u16) -> [u8; 2], mark: [u8; 2]| {
        let mut bytes = mark.to_vec();
        bytes.extend(SAMPLE.encode_utf16().flat_map(convert));
        bytes
    };
    let mut marked = vec![0xEF, 0xBB, 0xBF];
    marked.extend_from_slice(SAMPLE.as_bytes());
    [
        (Encoding::Utf8, SAMPLE.as_bytes().to_vec()),
        (Encoding::Utf8Bom, marked),
        (Encoding::Utf16Le, wide(u16::to_le_bytes, [0xFF, 0xFE])),
        (Encoding::Utf16Be, wide(u16::to_be_bytes, [0xFE, 0xFF])),
    ]
}

#[test]
fn heading_edit_keeps_other_bytes() {
    for (encoding, bytes) in encodings() {
        let (file, source) = MarkdownFile::open(&bytes, Limits::default()).unwrap();
        assert_eq!(file.encoding(), encoding);
        assert_eq!(file.write(&source).unwrap(), bytes);
        let mut session = MarkdownSession::new(source);
        let start = SAMPLE.find("июня").unwrap();
        let edit = session.model().replace(start..start + "июня".len(), "июля");
        session.commit(edit).unwrap();
        let saved = file.write(session.model()).unwrap();
        let (_, again) = MarkdownFile::open(&saved, Limits::default()).unwrap();
        assert_eq!(again.text(), SAMPLE.replace("июня", "июля"));
        assert_eq!(saved.len(), bytes.len());
        let different = saved.iter().zip(&bytes).filter(|(a, b)| a != b).count();
        assert_eq!(different, 1);
    }
}

#[test]
fn foreign_bytes_are_rejected_with_a_place() {
    let windows = b"\xCF\xF0\xE8\xE2\xE5\xF2";
    let error = MarkdownFile::open(windows, Limits::default()).unwrap_err();
    assert_eq!(
        error,
        MarkdownError::Encoding {
            name: "UTF-8",
            offset: 0
        }
    );
    let odd = MarkdownFile::open(&[0xFF, 0xFE, 0x41], Limits::default()).unwrap_err();
    assert_eq!(
        odd,
        MarkdownError::Encoding {
            name: "UTF-16 LE",
            offset: 2
        }
    );
    let binary = MarkdownFile::open(b"a\0b", Limits::default()).unwrap_err();
    assert_eq!(binary, MarkdownError::Binary);
}
