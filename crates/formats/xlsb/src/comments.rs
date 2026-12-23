//! Примечания листа.

use ro_calc::Range;
use ro_codecs::bytes::Put;
use ro_codecs::xml::{XmlTree, escape_text};

use crate::font::Font;
use crate::record::{Fields, PutFields, Records, put};
use crate::styles::Styles;
use crate::view::cell;
use crate::xml::{Element, Tag, close, root};
use crate::{XlsbError, ids, rich};

pub fn read(part: &str, data: &[u8], fonts: &[Font]) -> Result<String, XlsbError> {
    let mut output = root("comments");
    let mut is_open = false;
    for record in Records::open(part, data)? {
        let mut input = record.data;
        match record.id {
            ids::BEGIN_AUTHORS => output.push_str("<authors>"),
            ids::END_AUTHORS => close("authors", &mut output),
            ids::AUTHOR => {
                let author = input.string().unwrap_or_default();
                output.push_str(&format!("<author>{}</author>", escape_text(&author)));
            }
            ids::BEGIN_COMMENT_LIST => output.push_str("<commentList>"),
            ids::END_COMMENT_LIST => close("commentList", &mut output),
            ids::BEGIN_COMMENT => {
                let author = input.u32().unwrap_or(0);
                let place = input.range();
                is_open = place.is_some();
                if let Some(range) = place {
                    Tag::new("comment")
                        .with("ref", range.start)
                        .with("authorId", author)
                        .open(&mut output);
                }
            }
            ids::COMMENT_TEXT if is_open => {
                let text = rich::read(input, fonts).unwrap_or_default();
                Tag::new("text").around(&text, &mut output);
            }
            ids::END_COMMENT if is_open => {
                close("comment", &mut output);
                is_open = false;
            }
            _ => {}
        }
    }
    close("comments", &mut output);
    Ok(output)
}

pub fn data(tree: &XmlTree, styles: &mut Styles) -> Vec<u8> {
    let comments = Element::root(tree);
    let mut output = Vec::new();
    put(&mut output, ids::BEGIN_COMMENTS, &[]);
    put(&mut output, ids::BEGIN_AUTHORS, &[]);
    let authors = comments.child("authors");
    for author in authors.into_iter().flat_map(|list| list.all("author")) {
        let name: String = author.content().chars().take(54).collect();
        let mut data = Vec::new();
        data.put_string(if name.is_empty() { " " } else { &name });
        put(&mut output, ids::AUTHOR, &data);
    }
    put(&mut output, ids::END_AUTHORS, &[]);
    put(&mut output, ids::BEGIN_COMMENT_LIST, &[]);
    let list = comments.child("commentList");
    for comment in list.into_iter().flat_map(|list| list.all("comment")) {
        let mut data = Vec::new();
        data.put_u32(comment.number("authorId").unwrap_or(0));
        data.put_range(Range::cell(cell(comment, "ref")));
        data.put(&[0; 16]);
        put(&mut output, ids::BEGIN_COMMENT, &data);
        if let Some(text) = comment.child("text") {
            put(
                &mut output,
                ids::COMMENT_TEXT,
                &rich::data(text, styles, true),
            );
        }
        put(&mut output, ids::END_COMMENT, &[]);
    }
    put(&mut output, ids::END_COMMENT_LIST, &[]);
    put(&mut output, ids::END_COMMENTS, &[]);
    output
}
