use super::*;

fn paragraphs(html: &str) -> Vec<Paragraph> {
    let blocks = read(html).blocks.into_iter();
    blocks
        .filter_map(|block| match block {
            Block::Paragraph(paragraph) => Some(paragraph),
            Block::Table(_) => None,
        })
        .collect()
}

#[test]
fn text_keeps_its_look_and_loses_extra_spaces() {
    let all = paragraphs(
        "<h2>План</h2>\n<p>Один <b>два</b>\n  <a href='https://example.com/a'>три</a></p>\
         <p>&nbsp;</p><p><a href='javascript:x()'>нет</a><script>alert(1)</script></p>",
    );
    assert_eq!(all.len(), 4);
    assert_eq!(all[0].kind, Kind::Heading(2));
    assert_eq!(all[1].text(), "Один два три");
    let Piece::Text(_, look) = &all[1].pieces[1] else {
        panic!("текст")
    };
    assert!(look.bold);
    let Piece::Text(_, look) = &all[1].pieces[3] else {
        panic!("ссылка")
    };
    assert_eq!(look.link.as_deref(), Some("https://example.com/a"));
    assert!(all[2].is_empty());
    assert_eq!(all[3].text(), "нет");
    assert!(all[3].is_inline());
}

#[test]
fn lists_keep_levels() {
    let all = paragraphs("<ul><li>а<ol><li>б</li></ol></li><li><p>в</p></li></ul><p>г</p>");
    let items: Vec<_> = all
        .iter()
        .map(|one| {
            (
                one.text(),
                one.item.map(|item| (item.level, item.is_numbered)),
            )
        })
        .collect();
    let expected = [
        ("а".to_owned(), Some((0, false))),
        ("б".to_owned(), Some((1, true))),
        ("в".to_owned(), Some((0, false))),
        ("г".to_owned(), None),
    ];
    assert_eq!(items, expected);
}

#[test]
fn word_lists_lose_the_typed_marker() {
    let all = paragraphs(
        "<p class=MsoListParagraph style='mso-list:l0 level2 lfo1'>\
         <span style='mso-list:Ignore'>1.<span>&nbsp;&nbsp; </span></span>Пункт</p>",
    );
    assert_eq!(all[0].text(), "Пункт");
    let item = all[0].item.unwrap();
    assert_eq!((item.level, item.is_numbered), (1, true));
}

#[test]
fn table_cells_keep_fill_and_spans() {
    let page = read(
        "<style>.xl1{background:#FFFF00}</style><table><tr><td class=xl1 colspan=2>а</td></tr>\
         <tr><th>б</th><td>в<br>г</td></tr></table>",
    );
    let [Block::Table(table)] = &page.blocks[..] else {
        panic!("таблица")
    };
    assert_eq!(table.rows[0][0].fill, Some([255, 255, 0]));
    assert_eq!(table.rows[0][0].columns, 2);
    assert!(table.rows[1][0].is_heading);
    assert_eq!(table.rows[1][1].text(), "в\nг");
}

#[test]
fn deep_and_broken_markup_is_safe() {
    let deep = "<div>".repeat(5_000) + "текст";
    assert!(read(&deep).is_empty());
    assert!(!read("<table><tr><td>а<tr><td>б</table></b></p>в").is_empty());
}
