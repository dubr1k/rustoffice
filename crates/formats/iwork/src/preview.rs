//! Снимок страниц из файла. Нужен, когда само содержимое прочитать нельзя:
//! документ создан до 2013 года или повреждён.

use std::sync::Arc;

use ro_manuscript::{
    Block, Manuscript, PageSetup, Paragraph, ParagraphLook, Picture, Piece, Place, Section, Style,
};
use ro_opc::Package;

use crate::file::find;
use crate::{Content, Family};

/// PDF со всеми страницами или картинка первой из них.
pub fn read(package: &Package) -> Option<Content> {
    let part = |tail: &str| {
        let name = find(package, tail)?;
        // Рисунок из самого документа может называться так же.
        let is_own = !name.contains("Data/");
        is_own.then(|| package.part(name).ok()).flatten()
    };
    // Внутри не должен оказаться ещё один архив.
    let pages = part("QuickLook/Preview.pdf").filter(|own| own.starts_with(b"%PDF-"));
    if let Some(own) = pages {
        return Some(Content::Pages(own.to_vec()));
    }
    let names = [
        "preview.jpg",
        "preview-web.jpg",
        "QuickLook/Thumbnail.jpg",
        "preview-micro.jpg",
    ];
    names.into_iter().filter_map(part).find_map(picture)
}

fn picture(data: &[u8]) -> Option<Content> {
    let extension = Picture::sniff(data)?;
    let (width, height) = ro_codecs::raster::pixels(data)?;
    if width == 0 || height == 0 {
        return None;
    }
    let page = PageSetup::default();
    let room = (
        f64::from(page.width - page.left - page.right),
        // Строка с рисунком должна поместиться целиком.
        f64::from(page.height - page.top - page.bottom - 600),
    );
    let (width, height) = (f64::from(width), f64::from(height));
    let scale = (room.0 / width).min(room.1 / height);
    let picture = Picture {
        data: Arc::from(data),
        extension,
        width: (width * scale) as i32,
        height: (height * scale) as i32,
        crop: [0; 4],
        description: String::new(),
        place: Place::Inline,
    };
    Some(Content::Text(Box::new(Manuscript {
        styles: vec![Style {
            id: "Normal".to_owned(),
            name: "Normal".to_owned(),
            is_default: true,
            ..Style::default()
        }],
        blocks: vec![Block::Paragraph(Paragraph {
            look: ParagraphLook {
                after: Some(0),
                ..ParagraphLook::default()
            },
            pieces: vec![Piece::Picture(picture)],
            ..Paragraph::default()
        })],
        sections: vec![Section {
            page,
            ..Section::default()
        }],
        ..Manuscript::default()
    })))
}

/// Чей это документ, если его содержимое не читается: видно по именам частей.
pub fn family(package: &Package) -> Family {
    let has = |tail: &str| find(package, tail);
    if has("index.apxl").or(has("index.apxl.gz")).is_some()
        || package
            .part_names()
            .any(|name| name.contains("Index/Slide"))
    {
        return Family::Keynote;
    }
    // Корень старых таблиц записан в своём пространстве имён.
    let start = has("index.xml").and_then(|name| package.part(name).ok());
    let start = start.map(|own| &own[..own.len().min(4096)]);
    let is_book = start.is_some_and(|own| own.windows(12).any(|own| own == b"<ls:document"));
    match is_book {
        true => Family::Numbers,
        false => Family::Pages,
    }
}
