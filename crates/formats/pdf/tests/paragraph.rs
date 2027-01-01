//! Правка группы строк без надписей поверх страницы.
use ro_codecs::Limits;
use ro_pdf::{Document, Paragraph, ParagraphFont, Part, PdfSession};
use ro_pdf_format::PdfFile;

// Синтетическая страница с четырьмя строками на колонку. Операторы
// идут слева направо, затем сверху вниз. Нумерация начинается с заголовка.
fn columns() -> (PdfFile, PdfSession) {
    let source = include_bytes!("samples/columns.pdf");
    let (file, doc) = PdfFile::open(source.to_vec(), Limits::default()).unwrap();
    (file, PdfSession::new(doc))
}

#[test]
fn edit_alternating_lines_without_changing_the_other_column() {
    let (file, mut session) = columns();
    let original = session.model().clone();
    let page = &original.pages[0];
    assert_eq!(page.paragraph_lines(3), None);
    assert_eq!(page.column_lines(3).unwrap(), [1, 3, 5, 7]);
    assert_eq!(page.column_lines(8).unwrap(), [2, 4, 6, 8]);
    assert_eq!(page.column_from(3, 3).unwrap(), [3, 5, 7]);
    assert!(page.column_from(3, 4).is_err());
    assert!(page.column_from(0, 2).is_err());
    let mut input = Paragraph {
        lines: page.column_lines(3).unwrap(),
        width: Some(280.),
        text: "Первая строка\nВторая строка\nТретья строка".into(),
        font: ParagraphFont::UbuntuLight,
    };
    assert!(original.change_paragraph(0, &input).is_err());
    input.width = Some(page.paragraph_width(&input.lines).unwrap());
    session
        .commit(original.change_paragraph(0, &input).unwrap())
        .unwrap();
    assert_eq!(
        session.model().pages[0].column_lines(1).unwrap(),
        input.lines
    );
    assert_eq!(session.undo_depth(), 1);
    assert!(session.undo());
    assert_eq!(session.model(), &original);
    assert!(session.redo());
    let (doc, _) = save(&file, &session);
    let all = lines(&doc);
    assert_eq!(all.len(), 8);
    assert_eq!(
        [all[1], all[3], all[5]],
        ["Первая строка", "Вторая строка", "Третья строка"]
    );
    for i in [0, 2, 4, 6, 8] {
        let before = &page.text[i];
        let after = doc.pages[0]
            .text
            .iter()
            .find(|line| line.text == before.text)
            .unwrap();
        assert_eq!(before.rect, after.rect);
    }
}

#[test]
fn wrap_into_an_explicit_second_column_preserving_heading_and_unused_lines() {
    let (file, mut session) = columns();
    let original = session.model().clone();
    let page = &original.pages[0];
    let input = Paragraph {
        lines: vec![1, 3, 5],
        width: Some(50.),
        text: "Раз Два Три Четыре Пять Шесть Семь".into(),
        font: ParagraphFont::UbuntuLight,
    };
    assert!(page.wrap_paragraph(&input).is_err());
    let right = page.next_column(&input.lines).unwrap();
    assert_eq!(right, [2, 4, 6]);
    let wrapped = page.wrap_columns(&input, &right).unwrap();
    assert!(!wrapped[3].text.is_empty());
    assert_eq!(
        wrapped
            .iter()
            .filter(|row| !row.text.is_empty())
            .map(|row| row.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        input.text
    );
    let edit = original.change_columns(0, &input, &right).unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.undo_depth(), 1);
    let (doc, _) = save(&file, &session);
    for (i, row) in input.lines.iter().chain(&right).zip(wrapped) {
        let before = page.text[*i].rect;
        if !row.text.is_empty() {
            assert!(
                doc.pages[0]
                    .text
                    .iter()
                    .any(|line| line.text == row.text && line.rect.intersects(&before))
            );
        }
    }
    for i in [0, 7, 8] {
        assert!(doc.pages[0].text.contains(&page.text[i]));
    }
    assert!(session.undo());
    assert_eq!(session.model(), &original);
    assert!(session.redo());
    assert_eq!(save(&file, &session).0, doc);
}

#[test]
fn refuse_uncertain_or_overlapping_column_transitions() {
    let (_, session) = columns();
    let mut page = session.model().pages[0].clone();
    let mut input = Paragraph {
        lines: vec![1, 3, 5],
        width: None,
        text: "One\nTwo\nThree\nFour\nFive\nSix".into(),
        font: ParagraphFont::Original,
    };
    let right = [2, 4, 6];
    assert!(page.wrap_columns(&input, &right).is_ok());
    for wrong in [[2, 6, 8], [4, 6, 8], [1, 3, 5], [2, 4, 5]] {
        assert!(page.wrap_columns(&input, &wrong).is_err());
    }
    input.width = Some(280.);
    assert!(page.wrap_columns(&input, &right).is_err());
    input.width = None;
    input.text.push_str("\nSeven");
    assert!(page.wrap_columns(&input, &right).is_err());
    let mut note = page.text[4].clone();
    note.rect.x += 60.;
    page.text.push(note);
    assert!(page.next_column(&input.lines).is_none());
    page.text.pop();
    page.widgets.push(ro_pdf::Widget {
        field: ro_pdf::FieldId(1),
        state: None,
        rect: page.text[4].rect,
        turns: 0,
        is_shown: true,
        origin: None,
    });
    assert!(page.next_column(&input.lines).is_none());
    page.widgets.clear();
    page.text[6].rect.y += 6.;
    assert!(page.next_column(&input.lines).is_none());
}

#[test]
fn refuse_an_ambiguous_column_or_text_in_the_gap() {
    let (_, session) = columns();
    let mut page = session.model().pages[0].clone();
    let mut other = page.text[3].clone();
    page.text.push(other.clone());
    assert!(page.column_lines(3).is_none());
    assert!(page.column_from(1, 2).is_err());
    page.text.pop();
    other.rect.x += 100.;
    page.text.push(other);
    let input = Paragraph {
        lines: page.column_lines(1).unwrap(),
        text: "First\nSecond\nThird\nFourth".to_string(),
        width: None,
        font: ParagraphFont::Original,
    };
    assert!(page.wrap_paragraph(&input).is_err());
}

fn sample() -> (PdfFile, PdfSession) {
    let source = include_bytes!("../../../../fixtures/synthetic/F01.pdf");
    let (file, doc) = PdfFile::open(source.to_vec(), Limits::default()).unwrap();
    (file, PdfSession::new(doc))
}

fn change(text: &str) -> Paragraph {
    Paragraph {
        lines: 1..4,
        text: text.into(),
        width: None,
        font: ParagraphFont::Original,
    }
}

fn save(file: &PdfFile, session: &PdfSession) -> (Document, Vec<u8>) {
    file.check(&session.model().pages[0]).unwrap();
    let bytes = file.write(session.model()).unwrap();
    let (_, doc) = PdfFile::open(bytes.clone(), Limits::default()).unwrap();
    (doc, bytes)
}

fn lines(doc: &Document) -> Vec<&str> {
    doc.pages[0]
        .text
        .iter()
        .filter(|row| !row.is_blank())
        .map(|row| row.text.trim())
        .collect()
}

#[test]
fn original_font_and_one_undo_for_all_lines_including_the_cleared_one() {
    let (file, mut session) = sample();
    let original = session.model().clone();
    let page = &original.pages[0];
    assert_eq!(page.paragraph_lines(0), None);
    assert_eq!(page.paragraph_lines(2), Some(1..4));
    let input = change("Price: 4\r\nTotal: 8");
    let edit = original.change_paragraph(0, &input).unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.selection().part, Some(Part::Line(1)));
    assert_eq!(session.model().pages[0].paragraph_lines(1), Some(1..4));
    assert!(session.undo());
    assert_eq!(session.model(), &original);
    assert!(session.redo());
    let (reopened, bytes) = save(&file, &session);
    assert_eq!(
        lines(&reopened),
        ["Delivery report", "Price: 4", "Total: 8"]
    );
    assert_eq!(reopened.pages[0].annotations, page.annotations);
    for index in 1..=2 {
        let row = &reopened.pages[0].text[index];
        assert_eq!(row.size(), page.text[index].size());
        assert!((row.rect.y - page.text[index].rect.y).abs() < 0.01);
        assert!((row.rect.x - page.text[index].rect.x).abs() < 0.01);
    }
    assert!(!String::from_utf8_lossy(&bytes).contains("+Ubuntu-Light"));
    let edit = session
        .model()
        .change_paragraph(0, &change("One\nTwo\nThree"))
        .unwrap();
    session.commit(edit).unwrap();
    assert_eq!(
        lines(&save(&file, &session).0),
        ["Delivery report", "One", "Two", "Three"]
    );
}

#[test]
fn words_wrap_and_the_selected_font_covers_unchanged_letters_too() {
    let (file, mut session) = sample();
    let input = Paragraph {
        font: ParagraphFont::UbuntuLight,
        width: Some(51.0),
        ..change("Раз Два Три Четыре")
    };
    let edit = session.model().change_paragraph(0, &input).unwrap();
    session.commit(edit).unwrap();
    let (reopened, bytes) = save(&file, &session);
    assert_eq!(
        lines(&reopened),
        ["Delivery report", "Раз Два", "Три", "Четыре"]
    );
    assert!(String::from_utf8_lossy(&bytes).contains("+Ubuntu-Light"));
    let (file, mut session) = sample();
    let input = Paragraph {
        width: Some(90.0),
        font: ParagraphFont::UbuntuLight,
        ..change("Quantity: 4\nPrice: 12.5\nTotal: 50")
    };
    session
        .commit(session.model().change_paragraph(0, &input).unwrap())
        .unwrap();
    let (reopened, bytes) = save(&file, &session);
    assert_eq!(lines(&reopened), lines(session.model()));
    assert!(String::from_utf8_lossy(&bytes).contains("+Ubuntu-Light"));
}

#[test]
fn no_truncation_or_crossing_into_the_heading_or_another_column() {
    let (_, session) = sample();
    let doc = session.model();
    for input in [
        change("one\ntwo\nthree\nfour"),
        change("unbreakableunbreakableunbreakable"),
        change(" \n "),
        change("foo\tbar"),
        Paragraph {
            width: Some(f32::NAN),
            ..change("ok")
        },
        Paragraph {
            width: Some(600.0),
            ..change("ok")
        },
        Paragraph {
            lines: 0..3,
            ..change("ok")
        },
        Paragraph {
            lines: 1..usize::MAX,
            ..change("ok")
        },
    ] {
        assert!(doc.change_paragraph(0, &input).is_err(), "{input:?}");
    }
    let mut doc = doc.clone();
    let mut other = doc.pages[0].text[2].clone();
    other.rect.x += 120.0;
    doc.pages[0].text.push(other);
    let wide = Paragraph {
        width: Some(180.0),
        ..change("wide")
    };
    assert!(doc.change_paragraph(0, &wide).is_err());
    doc.pages[0].text[2].rect.x += 120.0;
    assert!(doc.change_paragraph(0, &change("ok")).is_err());
    assert_eq!(session.undo_depth(), 0);
}

#[test]
fn turns_do_not_change_the_choice_or_wrapping() {
    let (file, mut session) = sample();
    session
        .commit(session.model().turn_pages(0..1, 1).unwrap())
        .unwrap();
    assert_eq!(session.model().pages[0].paragraph_lines(2), Some(1..4));
    let edit = session
        .model()
        .change_paragraph(0, &change("Red\nGreen\nBlue"))
        .unwrap();
    session.commit(edit).unwrap();
    let (reopened, _) = save(&file, &session);
    let text = reopened.pages[0].plain_text();
    for word in ["Red", "Green", "Blue"] {
        assert!(text.contains(word), "{text}");
    }
}

#[test]
fn actual_glyph_bounds_are_checked_again_before_writing() {
    let (file, mut session) = sample();
    let input = change("One\nTwo\nThree");
    let edit = session.model().change_paragraph(0, &input).unwrap();
    session.commit(edit).unwrap();
    let mut doc = session.model().clone();
    // Даже при заниженной оценке ширины в модели запись не должна пройти.
    doc.pages[0].line_edits.get_mut(&1).unwrap().paragraph_width = Some(2.0);
    assert!(file.check(&doc.pages[0]).is_err());
    assert!(file.write(&doc).is_err());
}

#[test]
fn wrap_at_a_printed_hyphen_then_reuse_the_embedded_cyrillic_subset() {
    let (file, mut session) = sample();
    let mut input = Paragraph {
        width: Some(53.),
        font: ParagraphFont::UbuntuLight,
        ..change("Северо-Запад\nСевер")
    };
    let page = &session.model().pages[0];
    let rows = page.wrap_paragraph(&input).unwrap();
    assert_eq!(
        rows.iter()
            .map(|edit| edit.text.as_str())
            .collect::<Vec<_>>(),
        ["Северо-", "Запад", "Север"]
    );
    for text in [
        "Северо‑Запад",
        "Северо\u{a0}Запад",
        "Северо  Запад",
        "СевероЗапад",
    ] {
        let atomic = Paragraph {
            text: text.into(),
            ..input.clone()
        };
        assert!(page.wrap_paragraph(&atomic).is_err(), "{text}");
    }
    let edit = session.model().change_paragraph(0, &input).unwrap();
    session.commit(edit).unwrap();
    let (reopened, bytes) = save(&file, &session);
    assert_eq!(
        lines(&reopened),
        ["Delivery report", "Северо-", "Запад", "Север"]
    );
    let (file, doc) = PdfFile::open(bytes.clone(), Limits::default()).unwrap();
    input.text = "Запад\nСеверо-Запад".into();
    input.font = ParagraphFont::Original;
    let mut session = PdfSession::new(doc);
    session
        .commit(session.model().change_paragraph(0, &input).unwrap())
        .unwrap();
    assert!(session.undo());
    assert_eq!(file.write(session.model()).unwrap(), bytes);
    assert!(session.redo());
    let (second, after) = save(&file, &session);
    assert_eq!(
        lines(&second),
        ["Delivery report", "Запад", "Северо-", "Запад"]
    );
    let embedded = |bytes: &[u8]| String::from_utf8_lossy(bytes).matches("/FontFile2").count();
    assert_eq!(embedded(&bytes), 1);
    assert_eq!(embedded(&after), 1);
    for (a, b) in reopened.pages[0].text.iter().zip(&second.pages[0].text) {
        assert!((a.rect.y - b.rect.y).abs() < 0.01 && (a.rect.x - b.rect.x).abs() < 0.01);
        assert_eq!(a.size(), b.size());
    }
}

#[test]
fn a_short_line_must_not_grow_into_a_widget_or_a_note_inside_the_original_width() {
    let (_, session) = sample();
    let mut page = session.model().pages[0].clone();
    let input = change("One\nTwo\nTotal: 500");
    let mut note = page.text[3].clone();
    note.rect.x = page.text[3].rect.right() + 1.;
    note.rect.width = 3.;
    assert!(note.rect.right() < page.text[1].rect.right());
    page.widgets.push(ro_pdf::Widget {
        field: ro_pdf::FieldId(1),
        state: None,
        rect: note.rect,
        turns: 0,
        is_shown: true,
        origin: None,
    });
    assert!(page.wrap_paragraph(&input).is_err());
    page.widgets.clear();
    page.text.push(note);
    assert!(page.wrap_paragraph(&input).is_err());
    page.text.pop();
    assert!(page.wrap_paragraph(&input).is_ok());
}

#[test]
fn three_spaces_that_share_one_outline_keep_their_own_unicode() {
    let (file, mut session) = sample();
    let mut input = Paragraph {
        width: Some(170.),
        font: ParagraphFont::UbuntuLight,
        ..change("Цена 12\u{a0}345 рублей\nИтого 12\u{202f}345 рублей\n12 345")
    };
    session
        .commit(session.model().change_paragraph(0, &input).unwrap())
        .unwrap();
    let (first, bytes) = save(&file, &session);
    assert_eq!(&lines(&first)[1..], input.text.lines().collect::<Vec<_>>());
    let (file, doc) = PdfFile::open(bytes.clone(), Limits::default()).unwrap();
    let mut session = PdfSession::new(doc);
    input.font = ParagraphFont::Original;
    input.text = "Цена 12\u{202f}345 рублей\nИтого 12 345 рублей\n12\u{a0}345".into();
    session
        .commit(session.model().change_paragraph(0, &input).unwrap())
        .unwrap();
    let (second, _) = save(&file, &session);
    assert_eq!(&lines(&second)[1..], input.text.lines().collect::<Vec<_>>());
    assert!(session.undo());
    assert_eq!(file.write(session.model()).unwrap(), bytes);
}
