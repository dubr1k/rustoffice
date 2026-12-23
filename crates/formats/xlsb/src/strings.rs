//! Общие строки книги.

use ro_codecs::bytes::Put;
use ro_codecs::xml::XmlTree;

use crate::font::Font;
use crate::ids;
use crate::record::{Records, put};
use crate::styles::Styles;
use crate::xml::{Element, close, root};
use crate::{XlsbError, rich};

pub fn read(part: &str, data: &[u8], fonts: &[Font]) -> Result<String, XlsbError> {
    let mut output = root("sst");
    for record in Records::open(part, data)? {
        if record.id == ids::STRING_ITEM {
            output.push_str("<si>");
            // Строка без текста остаётся на своём месте: по номерам на неё
            // ссылаются ячейки.
            output.push_str(&rich::read(record.data, fonts).unwrap_or("<t></t>".to_owned()));
            output.push_str("</si>");
        }
    }
    close("sst", &mut output);
    Ok(output)
}

pub fn data(tree: &XmlTree, styles: &mut Styles) -> Vec<u8> {
    let list = Element::root(tree);
    let mut items = Vec::new();
    let mut count = 0_u32;
    for item in list.all("si") {
        put(
            &mut items,
            ids::STRING_ITEM,
            &rich::data(item, styles, false),
        );
        count += 1;
    }
    let mut data = Vec::new();
    data.put_u32(list.number("count").unwrap_or(count).max(count));
    data.put_u32(count);
    let mut output = Vec::new();
    put(&mut output, ids::BEGIN_STRINGS, &data);
    output.append(&mut items);
    put(&mut output, ids::END_STRINGS, &[]);
    output
}
