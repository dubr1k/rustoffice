//! Веб-страница целиком и текстовый документ.

mod document;
mod markup;
mod select;
mod sheet;
mod table;
mod tables;

use ro_codecs::charset::Charset;
use ro_i18n::{Language, Localize, Phrase};
use ro_manuscript::Manuscript;

use crate::read;

pub use markup::page;
pub use select::{PageNode, PageRow, select_rows};
pub use tables::{PageTable, page_tables};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageError {
    /// Записанная страница читается не так, как исходный документ.
    Unverified,
}

impl Localize for PageError {
    fn localize(&self, language: Language) -> String {
        let text = language.pick(
            "проверка страницы не прошла, файл не записан",
            "the page check failed, the file was not written",
        );
        text.to_owned()
    }
}

/// Сколько байтов в начале страницы просматривается в поисках кодировки.
const HEAD: usize = 4096;

/// Читает страницу в документ и сообщает, что из неё не перенесено. Сценарии
/// не выполняются, внешние адреса не открываются.
pub fn read_page(bytes: &[u8]) -> (Manuscript, Vec<Phrase>) {
    let text = charset(bytes).decode(bytes).0;
    let whole = read::whole(&text);
    let mut notices = Vec::new();
    if whole.missing > 0 {
        notices.push(Phrase::new(
            "Рисунки из других файлов не открыты: прочитаны только те, что лежат внутри страницы",
            "Pictures from other files were not opened: only those inside the page were read",
        ));
    }
    (document::manuscript(&whole.excerpt, &whole.title), notices)
}

/// Метка порядка байтов важнее объявления, а объявление — догадки.
fn charset(bytes: &[u8]) -> Charset {
    let guess = Charset::detect(bytes);
    if guess.name().starts_with("UTF-16") || bytes.starts_with(b"\xEF\xBB\xBF") {
        return guess;
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(HEAD)]).to_ascii_lowercase();
    let named = head.split("charset=").nth(1).map(|tail| {
        let tail = tail.trim_start_matches(['"', '\'', ' ']);
        let end =
            tail.find(|symbol: char| !(symbol.is_ascii_alphanumeric() || "-_:".contains(symbol)));
        &tail[..end.unwrap_or(tail.len())]
    });
    let known = named.and_then(Charset::by_name);
    // Объявление UTF-16 в байтах, где его видно, заведомо неверно.
    let known = known.filter(|known| !known.name().starts_with("UTF-16"));
    known.unwrap_or(guess)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_manuscript::{Block, List, Paragraph, Picture, Piece, Place, TextLook};

    #[test]
    fn a_page_in_an_old_charset_is_read() {
        let text = "<html><head><title>Отчёт</title><meta http-equiv='Content-Type' \
                    content='text/html; charset=windows-1251'></head><body><h1>Итоги</h1>\
                    <ol><li>Раз<li>Два</ol><p>Текст<img src='a.png'></p></body></html>";
        let bytes = Charset::by_name("windows-1251").unwrap().encode(text).0;
        let (manuscript, notices) = read_page(&bytes);
        assert_eq!(notices.len(), 1);
        let Block::Paragraph(heading) = &manuscript.blocks[0] else {
            panic!("ожидался абзац");
        };
        assert_eq!(
            (manuscript.heading(heading), heading.text()),
            (Some(1), "Итоги".into())
        );
        assert_eq!(manuscript.lists.len(), 1);
        assert_eq!(manuscript.blocks.len(), 4);
    }

    #[test]
    fn a_document_becomes_a_page_and_comes_back() {
        let mut manuscript = Manuscript::standard();
        manuscript.lists.push(List::simple(true));
        let mut heading = Paragraph {
            style: Some("Heading2".into()),
            ..Paragraph::default()
        };
        heading.push("A < B & «C»", &TextLook::default());
        let mut item = Paragraph::default();
        item.look.list = Some((0, 1));
        let bold = TextLook {
            bold: Some(true),
            ..TextLook::default()
        };
        item.push("два  пробела\tи\nстрока", &bold);
        item.pieces.push(Piece::Picture(Picture {
            data: b"\x89PNG"[..].into(),
            extension: "png",
            width: 200,
            height: 100,
            crop: [0; 4],
            description: "\"вид\"".into(),
            place: Place::Inline,
        }));
        manuscript.blocks = vec![Block::Paragraph(heading.clone()), Block::Paragraph(item)];
        let (html, notices) = page(&manuscript, "Т", Language::Russian).unwrap();
        assert!(notices.is_empty());
        let (again, _) = read_page(html.as_bytes());
        let texts: Vec<String> = again
            .blocks
            .iter()
            .map(|block| match block {
                Block::Paragraph(paragraph) => paragraph.text(),
                Block::Table(_) => String::new(),
            })
            .collect();
        assert_eq!(texts, ["A < B & «C»", "два  пробела\tи\nстрока"]);
        let Block::Paragraph(first) = &again.blocks[0] else {
            panic!("ожидался абзац");
        };
        assert_eq!(again.heading(first), Some(2));
    }
}
