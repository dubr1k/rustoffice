//! Пометки и распознанный текст дописываются, исходные байты не меняются.

use ro_codecs::Limits;
use ro_pdf::{
    Annotation, AnnotationKind, Document, EditError, OcrLayer, OcrWord, PdfSession, Rect,
};
use ro_pdf_format::{PdfError, PdfFile};

/// Собирает файл из объектов с номерами от единицы.
fn file(objects: &[String], stream_table: bool) -> Vec<u8> {
    let mut output = b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut places = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        places.push(output.len());
        output.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let start = output.len();
    let size = objects.len() + 1;
    if stream_table {
        let mut table = vec![0, 0, 0, 0, 0];
        for at in places.iter().chain([&start]) {
            table.push(1);
            table.extend_from_slice(&(*at as u32).to_be_bytes());
        }
        let head = format!(
            "{size} 0 obj\n<</Type/XRef/Size {}/W[1 4 0]/Root 1 0 R/Length {}>>\nstream\n",
            size + 1,
            table.len()
        );
        output.extend_from_slice(head.as_bytes());
        output.extend_from_slice(&table);
        output.extend_from_slice(b"\nendstream\nendobj\n");
    } else {
        output.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
        for at in places {
            output.extend_from_slice(format!("{at:010} 00000 n \n").as_bytes());
        }
        let tail = format!("trailer\n<</Size {size}/Root 1 0 R/ID[<01><02>]>>\n");
        output.extend_from_slice(tail.as_bytes());
    }
    output.extend_from_slice(format!("startxref\n{start}\n%%EOF").as_bytes());
    output
}

fn stream(content: &str) -> String {
    format!(
        "<</Length {}>>\nstream\n{content}\nendstream",
        content.len()
    )
}

/// Две страницы с общими ресурсами: обычная с пометкой и повёрнутая с
/// незакрытым состоянием графики.
fn sample(stream_table: bool) -> Vec<u8> {
    file(
        &[
            "<</Type/Catalog/Pages 2 0 R>>".into(),
            "<</Type/Pages/Count 2/Kids[3 0 R 5 0 R]/MediaBox[0 0 300 400]/Resources<</Font<</F 7 0 R>>>>>>".into(),
            "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Annots 8 0 R/Custom(\\)keep)>>".into(),
            stream("BT /F 20 Tf 30 300 Td (Total: 50) Tj 0 -40 Td (Second line) Tj ET"),
            "<</Type/Page/Parent 2 0 R/Rotate 90/Contents[6 0 R]>>".into(),
            stream("q 2 0 0 2 10 10 cm BT /F 10 Tf 5 5 Td (Rotated) Tj ET"),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
            "[9 0 R 10 0 R 11 0 R]".into(),
            "<</Type/Annot/Subtype/Text/Rect[250 350 270 370]/Contents(Old \\227 note)/T(Anna)/C[1 0 0]/RC(x)/Popup 10 0 R/Unknown[1 2]>>".into(),
            "<</Type/Annot/Subtype/Popup/Rect[0 0 9 9]/Parent 9 0 R>>".into(),
            "<</Type/Annot/Subtype/Link/Rect[30 300 90 320]/A<</S/URI/URI(https://example.com)>>>>".into(),
        ],
        stream_table,
    )
}

fn open(bytes: &[u8]) -> (PdfFile, Document) {
    PdfFile::open(bytes, Limits::default()).unwrap()
}

fn word(text: &str, rect: Rect, line: u32) -> OcrWord {
    OcrWord {
        text: text.into(),
        rect,
        confidence: 90.0,
        corrected: false,
        line,
    }
}

fn near(a: &Rect, b: &Rect) -> bool {
    let pairs = [
        (a.x, b.x),
        (a.y, b.y),
        (a.width, b.width),
        (a.height, b.height),
    ];
    pairs.iter().all(|(a, b)| (a - b).abs() < 0.6)
}

#[test]
fn duplicated_pages_keep_unsaved_rotation_and_independent_annotations() {
    let bytes = sample(false);
    let (file, document) = open(&bytes);
    let mut session = PdfSession::new(document);
    let turn = session.model().turn_pages(0..1, 1).unwrap();
    session.commit(turn).unwrap();
    let edit = file.duplicate_pages(session.model(), &[0, 1]).unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.selection().pages(), 2..4);
    let pages = &session.model().pages;
    assert_ne!(pages[0].annotations[0].id, pages[2].annotations[0].id);
    assert!(file.duplicate_pages(session.model(), &[0, 0]).is_err());
    let saved = file.write(session.model()).unwrap();
    let (_, reopened) = open(&saved);
    assert_eq!(reopened.pages.len(), 4);
    assert_eq!(reopened.pages[2].rotation, reopened.pages[0].rotation);
    assert_eq!(reopened.pages[2].annotations[0].contents, "Old Š note");
    assert_eq!(reopened.pages[3].plain_text(), "Rotated");
    assert!(session.undo());
    assert_eq!(session.model().pages.len(), 2);
}

#[test]
fn inserting_selected_pages_preserves_notes_order_and_undo() {
    let source = sample(false);
    let (other, origin) = open(&source);
    let import = std::sync::Arc::new(other.into_import(origin).unwrap());
    assert!(matches!(
        import.check_pages(&[0, 0]),
        Err(EditError::InvalidImport)
    ));
    let (file, document) = open(&source);
    let mut session = PdfSession::new(document);
    let edit = session
        .model()
        .import_pages(1, &[(import, vec![1, 0])])
        .unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.selection().pages(), 1..3);
    let saved = file.write(session.model()).unwrap();
    let (_, reopened) = open(&saved);
    assert_eq!(reopened.pages.len(), 4);
    assert_eq!(reopened.pages[1].plain_text(), "Rotated");
    let note = &reopened.pages[2].annotations[0];
    assert_eq!(note.contents, "Old Š note");
    assert_eq!(note.author, "Anna");
    assert_ne!(note.id, reopened.pages[0].annotations[0].id);
    assert!(session.undo());
    assert_eq!(file.write(session.model()).unwrap(), source);
}

#[test]
fn reads_text_geometry_and_annotations() {
    for bytes in [sample(false), sample(true)] {
        let (_, document) = open(&bytes);
        let page = &document.pages[0];
        assert_eq!((page.width, page.height, page.rotation), (300.0, 400.0, 0));
        assert_eq!(page.plain_text(), "Total: 50\nSecond line");
        let line = &page.text[0].rect;
        assert!(
            (line.x - 30.0).abs() < 0.1 && (line.bottom() - 104.0).abs() < 0.1,
            "{line:?}"
        );
        // Ссылка и всплывающее окно пометками не считаются.
        assert_eq!(page.annotations.len(), 1);
        let note = &page.annotations[0];
        assert_eq!(
            (note.kind, note.contents.as_str()),
            (AnnotationKind::Note, "Old Š note")
        );
        assert_eq!((note.author.as_str(), note.color), ("Anna", [255, 0, 0]));
        assert!(near(&note.rect, &Rect::new(250.0, 30.0, 20.0, 20.0)));
        let rotated = &document.pages[1];
        assert_eq!(
            (rotated.width, rotated.height, rotated.rotation),
            (400.0, 300.0, 90)
        );
        assert_eq!(rotated.plain_text(), "Rotated");
        assert!(document.read_only.is_none() && !document.is_signed);
    }
}

#[test]
fn untouched_file_is_returned_byte_for_byte() {
    let bytes = sample(false);
    let (file, document) = open(&bytes);
    assert_eq!(file.write(&document).unwrap(), bytes);
}

#[test]
fn annotations_are_appended_and_undone() {
    for bytes in [sample(false), sample(true)] {
        let (file, document) = open(&bytes);
        let mut session = PdfSession::new(document);
        let area = Rect::new(30.0, 85.0, 90.0, 20.0);
        for (page, kind) in [
            (0, AnnotationKind::Highlight),
            (1, AnnotationKind::Rectangle),
            (1, AnnotationKind::Note),
        ] {
            let edit = session
                .model()
                .annotate(page, kind, area, "Проверить №5 🙂", "Иван");
            session.commit(edit.unwrap()).unwrap();
        }
        let saved = file.write(session.model()).unwrap();
        assert!(saved.starts_with(&bytes));
        let (again, reopened) = open(&saved);
        let added: Vec<&Annotation> = reopened
            .pages
            .iter()
            .flat_map(|page| &page.annotations)
            .collect();
        assert_eq!(added.len(), 4);
        for mark in &added[1..] {
            assert_eq!(
                (mark.contents.as_str(), mark.author.as_str()),
                ("Проверить №5 🙂", "Иван")
            );
            assert!(near(&mark.rect, &area), "{:?}", mark.rect);
        }
        // Незнакомый ключ страницы и ссылка остались на месте.
        let tail = String::from_utf8_lossy(&saved[bytes.len()..]).into_owned();
        assert!(
            tail.contains("/Custom (\\)keep)") && tail.contains("11 0 R"),
            "{tail}"
        );

        // Вторая редакция поверх первой: правка и удаление.
        let mut second = PdfSession::new(reopened);
        let old = second.model().pages[0].annotations[0].id;
        let edit = second.model().set_contents(0, old, "Новый текст").unwrap();
        second.commit(edit).unwrap();
        let highlight = second.model().pages[0].annotations[1].id;
        let edit = second.model().remove_annotation(0, highlight).unwrap();
        second.commit(edit).unwrap();
        let (_, last) = open(&again.write(second.model()).unwrap());
        let marks = &last.pages[0].annotations;
        assert_eq!(
            (marks.len(), marks[0].contents.as_str()),
            (1, "Новый текст")
        );
        assert_eq!(last.pages[1].annotations.len(), 2);

        while session.undo() {}
        assert_eq!(file.write(session.model()).unwrap(), bytes);
    }
}

#[test]
fn removed_note_takes_its_popup_along() {
    let bytes = sample(false);
    let (file, document) = open(&bytes);
    let mut session = PdfSession::new(document);
    let id = session.model().pages[0].annotations[0].id;
    let edit = session.model().remove_annotation(0, id).unwrap();
    session.commit(edit).unwrap();
    let saved = file.write(session.model()).unwrap();
    let tail = String::from_utf8_lossy(&saved[bytes.len()..]).into_owned();
    assert!(tail.contains("/Annots [11 0 R]"), "{tail}");
    assert!(open(&saved).1.pages[0].annotations.is_empty());
}

#[test]
fn recognized_text_becomes_searchable() {
    for bytes in [sample(false), sample(true)] {
        let (file, document) = open(&bytes);
        let mut session = PdfSession::new(document);
        for page in 0..2 {
            // Редкие символы займут несколько таблиц кодов.
            let many: String = ('\u{4E00}'..).take(300).collect();
            let layer = OcrLayer {
                region: Rect::new(20.0, 200.0, 250.0, 60.0),
                language: "rus".into(),
                words: vec![
                    word("Итого", Rect::new(20.0, 200.0, 50.0, 12.0), 0),
                    word("50 ₽", Rect::new(80.0, 200.0, 40.0, 12.0), 0),
                    word("вторая", Rect::new(20.0, 220.0, 60.0, 12.0), 1),
                    word(&many, Rect::new(20.0, 240.0, 250.0, 12.0), 2),
                ],
                turns: 0,
            };
            let edit = session.model().accept_ocr(page, layer).unwrap();
            session.commit(edit).unwrap();
        }
        let saved = file.write(session.model()).unwrap();
        assert!(saved.starts_with(&bytes));
        let (_, reopened) = open(&without_index(&saved));
        for (page, first) in [(0, "Total: 50"), (1, "Rotated")] {
            let page = &reopened.pages[page];
            assert!(page.plain_text().starts_with(first));
            let line = page
                .text
                .iter()
                .find(|line| line.text.starts_with("Итого"))
                .unwrap();
            assert_eq!(line.text, "Итого 50 ₽");
            let many: String = ('\u{4E00}'..).take(300).collect();
            assert_eq!(page.text.last().unwrap().text, many);
            assert!(
                near(&line.rect, &Rect::new(20.0, 200.0, 100.0, 12.0)),
                "{:?}",
                line.rect
            );
            // Повторное распознавание той же области отклоняется.
            assert!(page.has_text_in(&Rect::new(20.0, 200.0, 50.0, 10.0)));
        }
        let again = reopened.ocr_region(0, Rect::new(20.0, 200.0, 50.0, 12.0));
        assert_eq!(again, Err(EditError::AlreadyHasText));
    }
}

/// PDFKit пропускает даже непустые шрифты Type 3 при поиске.
/// Невидимость OCR обеспечивает режим текста. И буквы, и их координаты
/// должны сохраниться без единого изменённого пикселя.
#[test]
fn recognized_text_uses_searchable_fonts_without_painting() {
    let source = sample(false);
    let (file, document) = open(&source);
    let mut session = PdfSession::new(document);
    let text = "Количество: 4 № 🙂 / Qty: 4";
    let rect = Rect::new(30.0, 205.0, 190.0, 18.0);
    for page in 0..2 {
        let layer = OcrLayer {
            region: rect,
            language: "rus+eng".into(),
            words: vec![word(text, rect, 0)],
            turns: 0,
        };
        let edit = session.model().accept_ocr(page, layer).unwrap();
        session.commit(edit).unwrap();
    }
    let saved = file.write(session.model()).unwrap();
    let added = String::from_utf8_lossy(&saved[source.len()..]);
    assert!(!added.contains("/Type3"), "PDFKit не ищет по слою Type 3");
    assert!(added.contains("/ToUnicode"));
    let (_, after) = open(&without_index(&saved));
    let before_pixels = ro_render_pdf::Renderer::open(source.into()).unwrap();
    let after_pixels = ro_render_pdf::Renderer::open(saved.into()).unwrap();
    for (index, page) in after.pages.iter().enumerate() {
        let last = page.text.last().unwrap();
        assert_eq!(last.text, text);
        assert!(near(&last.rect, &rect), "{:?}", last.rect);
        let before = before_pixels.page(index, 1.0).unwrap();
        let after = after_pixels.page(index, 1.0).unwrap();
        assert!(before.pixels == after.pixels, "страница {}", index + 1);
    }
}

/// Слова одной строки остаются строкой: узкий промежуток, разная высота и
/// пересечение областей её не разрывают. Сильно наклонённая строка не
/// накрывает соседние.
#[test]
fn recognized_words_stay_on_their_line() {
    let (file, document) = open(&sample(false));
    let mut session = PdfSession::new(document);
    let layer = OcrLayer {
        region: Rect::new(20.0, 200.0, 250.0, 100.0),
        language: "rus".into(),
        words: vec![
            word("№", Rect::new(20.0, 200.0, 16.0, 12.0), 0),
            word("7", Rect::new(38.0, 202.0, 6.0, 9.0), 0),
            word("Количество:", Rect::new(20.0, 220.0, 113.0, 15.0), 1),
            word("4", Rect::new(123.0, 221.0, 10.0, 12.0), 1),
            word("наклон", Rect::new(20.0, 250.0, 60.0, 12.0), 2),
            word("строки", Rect::new(180.0, 270.0, 60.0, 12.0), 2),
        ],
        turns: 0,
    };
    let edit = session.model().accept_ocr(0, layer).unwrap();
    session.commit(edit).unwrap();
    let (_, reopened) = open(&without_index(&file.write(session.model()).unwrap()));
    let lines = reopened.pages[0].text.iter().skip(2);
    let lines: Vec<&str> = lines.map(|line| line.text.as_str()).collect();
    assert_eq!(lines, ["№ 7", "Количество: 4", "наклон", "строки"]);
    let tilted = &reopened.pages[0].text[4].rect;
    assert!(
        near(tilted, &Rect::new(20.0, 250.0, 60.0, 12.0)),
        "{tilted:?}"
    );
}

#[test]
fn damaged_files_never_panic() {
    let bytes = sample(false);
    for end in (0..bytes.len()).step_by(7) {
        if let Ok((file, document)) = PdfFile::open(&bytes[..end], Limits::default()) {
            // Таблицы в конце нет: файл виден, но дописать его нельзя.
            assert!(document.read_only.is_some());
            file.write(&document).unwrap();
        }
    }
    let mut state = 0x2026_1219_u64;
    for _ in 0..400 {
        let mut broken = bytes.clone();
        for _ in 0..3 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let at = (state % broken.len() as u64) as usize;
            broken[at] = (state >> 32) as u8;
        }
        let Ok((file, document)) = PdfFile::open(broken.clone(), Limits::default()) else {
            continue;
        };
        if document.pages.is_empty() {
            continue;
        }
        let mut session = PdfSession::new(document);
        let area = Rect::new(10.0, 10.0, 50.0, 50.0);
        let edit = session
            .model()
            .annotate(0, AnnotationKind::Rectangle, area, "x", "");
        let Ok(()) = edit.and_then(|edit| session.commit(edit).map(drop)) else {
            continue;
        };
        // Запись либо проходит проверку, либо отклоняется.
        if let Ok(saved) = file.write(session.model()) {
            assert!(saved.starts_with(&broken));
        }
    }
    let error = PdfFile::open(&b"not a pdf"[..], Limits::default()).err();
    assert!(matches!(error, Some(PdfError::Codec(_))));
}

/// Читает PDF как сторонняя программа без поддержки адресов слов.
/// Подмена одного байта сохраняет длину объектов и все смещения xref.
fn without_index(bytes: &[u8]) -> Vec<u8> {
    let mut output = bytes.to_vec();
    let marker = b"/RoOcrVersion 1";
    for index in 0..output.len().saturating_sub(marker.len()) {
        if output[index..].starts_with(marker) {
            output[index + marker.len() - 1] = b'9';
        }
    }
    output
}

fn scanned() -> Vec<u8> {
    let source = file(&[
        "<</Type/Catalog/Pages 2 0 R>>".into(),
        "<</Type/Pages/Count 2/Kids[3 0 R 6 0 R]/MediaBox[0 0 300 400]>>".into(),
        "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</P 5 0 R>>>>>>".into(),
        stream("q 240 0 0 80 20 130 cm /P Do Q"),
        "<</Type/XObject/Subtype/Image/Width 4/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8/Length 4>>\nstream\nABCD\nendstream".into(),
        "<</Type/Page/Parent 2 0 R/Contents 7 0 R>>".into(),
        stream("0.4 g 20 200 30 40 re f"),
    ], false);
    let (file, doc) = open(&source);
    let mut session = PdfSession::new(doc);
    let layer = OcrLayer {
        language: "rus+eng".into(),
        region: Rect::new(20., 190., 240., 80.),
        turns: 0,
        words: vec![
            word("Итого", Rect::new(30., 210., 50., 14.), 1),
            word("1О5", Rect::new(90., 211., 26., 12.), 1),
        ],
    };
    session
        .commit(session.model().accept_ocr(0, layer).unwrap())
        .unwrap();
    session
        .commit(session.model().correct_word(0, 0, 1, "105").unwrap())
        .unwrap();
    file.write(session.model()).unwrap()
}

#[test]
fn corrects_a_saved_word_twice_without_painting_or_repeating_it() {
    let original = scanned();
    let before = ro_render_pdf::Renderer::open(original.clone().into()).unwrap();
    let (file, doc) = open(&original);
    assert_eq!(doc.pages[0].plain_text(), "Итого 105");
    assert!(doc.pages[0].text.is_empty());
    assert_eq!(doc.pages[0].ocr[0].language, "rus+eng");
    let known = &doc.pages[0].ocr[0].words[1];
    assert!(known.corrected);
    assert_eq!(known.rect, Rect::new(90., 211., 26., 12.));
    let mut session = PdfSession::new(doc);
    session
        .commit(session.model().correct_word(0, 0, 1, "106").unwrap())
        .unwrap();
    assert!(session.undo());
    assert_eq!(file.write(session.model()).unwrap(), original);
    assert!(session.redo());
    let saved = file.write(session.model()).unwrap();
    assert!(!saved.starts_with(&original));
    let after = ro_render_pdf::Renderer::open(saved.clone().into()).unwrap();
    for index in 0..2 {
        assert!(before.page(index, 1.).unwrap().pixels == after.page(index, 1.).unwrap().pixels);
    }
    let raw = open(&without_index(&saved)).1;
    assert_eq!(raw.pages[0].plain_text(), "Итого 106");
    let (file, doc) = open(&saved);
    let mut session = PdfSession::new(doc);
    session
        .commit(session.model().turn_pages(0..1, 1).unwrap())
        .unwrap();
    session
        .commit(session.model().move_pages(0..1, 1).unwrap())
        .unwrap();
    let rotated = file.write(session.model()).unwrap();
    let (file, doc) = open(&rotated);
    assert_eq!(
        doc.pages[1].ocr[0].words[1].rect,
        Rect::new(177., 90., 12., 26.)
    );
    let mut session = PdfSession::new(doc);
    session
        .commit(session.model().correct_word(1, 0, 1, "107").unwrap())
        .unwrap();
    let last = file.write(session.model()).unwrap();
    assert_eq!(open(&last).1.pages[1].plain_text(), "Итого 107");
    assert_eq!(
        open(&without_index(&last)).1.pages[1].plain_text(),
        "Итого 107"
    );
}

#[test]
fn unrecognized_layer_stays_readable_and_is_never_guessed() {
    let bytes = without_index(&scanned());
    let (file, doc) = open(&bytes);
    assert!(!file.notices().is_empty());
    assert_eq!(doc.pages[0].plain_text(), "Итого 105");
    assert!(matches!(
        doc.correct_word(0, 0, 1, "106"),
        Err(EditError::UnknownWord)
    ));
    assert_eq!(file.write(&doc).unwrap(), bytes);
}

#[test]
fn redacting_a_reopened_scan_does_not_restore_erased_words() {
    let (file, doc) = open(&scanned());
    let mut session = PdfSession::new(doc);
    let area = Rect::new(86., 203., 42., 28.);
    let edit = session
        .model()
        .redact(0, area, ro_pdf::Caption::default())
        .unwrap();
    session.commit(edit).unwrap();
    let saved = file.write(session.model()).unwrap();
    let (file, doc) = open(&saved);
    assert!(doc.pages[0].ocr.is_empty());
    assert_eq!(doc.pages[0].plain_text().trim(), "Итого");
    assert!(doc.correct_word(0, 0, 1, "106").is_err());
    let mut session = PdfSession::new(doc);
    session
        .commit(session.model().turn_pages(0..1, 1).unwrap())
        .unwrap();
    let last = file.write(session.model()).unwrap();
    assert!(!open(&last).1.pages[0].plain_text().contains("105"));
}

#[test]
fn changed_font_is_not_an_authorization_to_rewrite_the_layer() {
    let mut bytes = scanned();
    let marker = b"/BaseFont /Courier";
    let at = bytes
        .windows(marker.len())
        .position(|v| v == marker)
        .unwrap();
    bytes[at + marker.len() - 1] = b'x';
    let (file, doc) = open(&bytes);
    assert!(doc.pages[0].ocr.is_empty());
    assert!(!file.notices().is_empty());
    assert_eq!(file.write(&doc).unwrap(), bytes);
}

#[test]
fn editing_a_visible_line_and_a_saved_word_keeps_both_changes() {
    let (file, doc) = open(&sample(false));
    let mut session = PdfSession::new(doc);
    let rect = Rect::new(30., 210., 50., 14.);
    let layer = OcrLayer {
        region: rect,
        words: vec![word("105", rect, 0)],
        ..Default::default()
    };
    session
        .commit(session.model().accept_ocr(0, layer).unwrap())
        .unwrap();
    let (file, doc) = open(&file.write(session.model()).unwrap());
    let mut session = PdfSession::new(doc);
    let change = ro_pdf::LineChange {
        text: Some("Total: 55".into()),
        ..Default::default()
    };
    session
        .commit(session.model().change_line(0, 0, &change).unwrap())
        .unwrap();
    session
        .commit(session.model().correct_word(0, 0, 0, "106").unwrap())
        .unwrap();
    let result = file.write(session.model()).unwrap();
    let (_, doc) = open(&result);
    assert_eq!(doc.pages[0].plain_text(), "Total: 55\nSecond line\n106");
    assert_eq!(doc.pages[0].ocr[0].words[0].text, "106");
}

/// Читаем все таблицы страницы, включая те, к которым больше нет обращений Tf.
fn ocr_maps(bytes: &[u8]) -> Vec<String> {
    use hayro_interpret::hayro_syntax::{
        Pdf,
        object::{Dict, Stream},
    };
    use std::sync::Arc;
    let input: Arc<[u8]> = bytes.into();
    let pdf = Pdf::new(Arc::new(input)).unwrap();
    let page = pdf.pages().first().unwrap();
    let fonts = &page.resources().fonts;
    let mut maps = Vec::new();
    for name in fonts
        .keys()
        .filter(|name| name.as_str().starts_with("RoOcr"))
    {
        let font = fonts.get::<Dict<'_>>(name.as_str()).unwrap();
        let map = font.get::<Stream<'_>>("ToUnicode").unwrap();
        maps.push(String::from_utf8(map.decoded_data().unwrap().into_owned()).unwrap());
    }
    maps
}

#[test]
fn old_digits_do_not_survive_in_ocr_character_maps() {
    let source = scanned();
    let maps = ocr_maps(&source);
    assert_eq!(maps.len(), 1);
    for code in ["0031", "0030", "0035"] {
        assert!(maps[0].contains(&format!("<{code}>")));
    }
    let (file, doc) = open(&source);
    let mut session = PdfSession::new(doc);
    session
        .commit(session.model().correct_word(0, 0, 1, "106").unwrap())
        .unwrap();
    let corrected = file.write(session.model()).unwrap();
    let maps = ocr_maps(&corrected);
    assert_eq!(maps.len(), 1);
    assert!(!maps[0].contains("<0035>"));
    assert!(maps[0].contains("<0036>"));

    for bytes in [source, corrected] {
        let (file, doc) = open(&bytes);
        let mut session = PdfSession::new(doc);
        let area = Rect::new(86., 203., 42., 28.);
        session
            .commit(
                session
                    .model()
                    .redact(0, area, ro_pdf::Caption::default())
                    .unwrap(),
            )
            .unwrap();
        let saved = file.write(session.model()).unwrap();
        let maps = ocr_maps(&saved);
        assert_eq!(maps.len(), 1);
        assert!(maps[0].contains("<0418>"));
        for code in ["0031", "0030", "0035", "0036"] {
            assert!(!maps[0].contains(&format!("<{code}>")));
        }
        assert_eq!(open(&saved).1.pages[0].plain_text(), "Итого");
    }
}

#[test]
fn another_reference_to_the_original_character_map_blocks_redaction() {
    use hayro_interpret::hayro_syntax::{Pdf, object::Dict};
    use std::sync::Arc;
    let mut bytes = scanned();
    let data: Arc<[u8]> = bytes.clone().into();
    let pdf = Pdf::new(Arc::new(data)).unwrap();
    let fonts = &pdf.pages().first().unwrap().resources().fonts;
    let font = fonts.get::<Dict<'_>>("RoOcr1").unwrap();
    let map = font.get_ref("ToUnicode").unwrap();
    // Вместо потока второй страницы ставим постороннюю ссылку на карту.
    // Длина словаря и все смещения остаются прежними.
    let contents = b"/Contents 7 0 R";
    let at = bytes
        .windows(contents.len())
        .position(|v| v == contents)
        .unwrap();
    let link = format!("/Keep {} {} R", map.obj_number, map.gen_number);
    let slot = &mut bytes[at..at + contents.len()];
    slot.fill(b' ');
    slot[..link.len()].copy_from_slice(link.as_bytes());
    let (file, doc) = open(&bytes);
    assert_eq!(doc.pages[0].ocr[0].text(), "Итого 105");
    let mut session = PdfSession::new(doc);
    let area = Rect::new(86., 203., 42., 28.);
    session
        .commit(
            session
                .model()
                .redact(0, area, ro_pdf::Caption::default())
                .unwrap(),
        )
        .unwrap();
    assert!(matches!(
        file.write(session.model()),
        Err(PdfError::Unsupported(_))
    ));
}

#[test]
fn free_text_appearance_uses_one_embedded_font_instead_of_duplicate_letter_paths() {
    use hayro_interpret::hayro_syntax::{
        Pdf,
        object::{Dict, ObjectIdentifier, Stream},
    };
    use std::sync::Arc;
    let (file, document) = open(&sample(false));
    let mut session = PdfSession::new(document);
    let label = ro_pdf::PageLabel {
        prefix: "Дело-".into(),
        ..Default::default()
    };
    session
        .commit(session.model().add_page_labels(0..2, &label).unwrap())
        .unwrap();
    let bytes = file.write(session.model()).unwrap();
    let (_, reopened) = open(&bytes);
    let data: Arc<[u8]> = bytes.into();
    let pdf = Pdf::new(Arc::new(data)).unwrap();
    let mut fonts = Vec::new();
    for (index, page) in pdf.pages().iter().enumerate() {
        let mark = reopened.pages[index].annotations.last().unwrap();
        let (id, generation) = mark.origin.unwrap();
        let reference = ObjectIdentifier::new(id, i32::from(generation));
        let dict = page.xref().get::<Dict<'_>>(reference).unwrap();
        let appearance = dict
            .get::<Dict<'_>>("AP")
            .unwrap()
            .get::<Stream<'_>>("N")
            .unwrap();
        let body = String::from_utf8(appearance.decoded_data().unwrap().into_owned()).unwrap();
        // PDF Expert восстанавливает FreeText по Contents и дополнительно
        // показывает графику из AP. Контуры здесь дали бы вторую надпись.
        assert_eq!(body.matches(" Tj").count(), 1);
        assert!(!body.contains(" m ") && !body.contains(" f"));
        let matrix = if index == 0 { "1 0 0 1" } else { "0 1 -1 0" };
        assert!(body.contains(matrix), "{body}");
        let resources = appearance.dict().get::<Dict<'_>>("Resources").unwrap();
        let dictionary = resources.get::<Dict<'_>>("Font").unwrap();
        fonts.push(dictionary.get_ref("RoText").unwrap().obj_number);
        let font = dictionary.get::<Dict<'_>>("RoText").unwrap();
        let map = font.get::<Stream<'_>>("ToUnicode").unwrap();
        assert!(String::from_utf8_lossy(&map.decoded_data().unwrap()).contains("<0414>"));
    }
    assert_eq!(fonts[0], fonts[1]);
}

#[test]
fn free_text_tabs_and_nonbreaking_spaces_keep_their_width_and_original_contents() {
    use ro_render_pdf::Renderer;
    let (file, doc) = open(&sample(false));
    let mut session = PdfSession::new(doc);
    let area = Rect::new(54., 192., 160., 48.);
    let render = |text: &str, session: &mut PdfSession| {
        let edit = session
            .model()
            .annotate(0, AnnotationKind::TextBox, area, text, "")
            .unwrap();
        session.commit(edit).unwrap();
        let bytes = file.write(session.model()).unwrap();
        let (_, model) = open(&bytes);
        assert_eq!(model.pages[0].annotations.last().unwrap().contents, text);
        let image = Renderer::open(bytes.into())
            .unwrap()
            .region(0, area, 2.)
            .unwrap();
        assert!(image.pixels.iter().any(|channel| *channel < 100));
        session.undo();
        image.pixels
    };
    let expected = render("A    Б В Г\nД Е", &mut session);
    assert_eq!(render("A\tБ\u{a0}В\u{202f}Г\nД Е", &mut session), expected);
}

#[test]
fn page_headers_reopen_as_editable_text_on_both_page_orientations() {
    let bytes = sample(false);
    let (file, document) = open(&bytes);
    let mut session = PdfSession::new(document);
    let label = ro_pdf::PageLabel {
        top: true,
        prefix: "Лист ".into(),
        numbering: ro_pdf::Numbering::RomanUpper,
        start: 4,
        ..ro_pdf::PageLabel::default()
    };
    let headers = session.model().add_page_labels(0..2, &label).unwrap();
    session.commit(headers).unwrap();
    let saved = file.write(session.model()).unwrap();
    assert!(saved.starts_with(&bytes));
    let (_, reopened) = open(&saved);
    assert_eq!(reopened.pages[0].annotations[0].contents, "Old Š note");
    for (index, expected) in [(0, "Лист IV"), (1, "Лист V")] {
        let mark = reopened.pages[index].annotations.last().unwrap();
        let original = session.model().pages[index].annotations.last().unwrap();
        assert_eq!(mark.contents, expected);
        assert_eq!(mark.kind, AnnotationKind::TextBox);
        assert!(mark.has_free_text());
        assert!(near(&original.rect, &mark.rect));
        assert!((mark.rect.y - 18.).abs() < 0.6);
    }
    assert!(session.undo());
    assert_eq!(file.write(session.model()).unwrap(), bytes);
}

#[test]
fn side_and_edge_margins_survive_reopening_on_rotated_pages() {
    let (file, document) = open(&sample(false));
    let mut session = PdfSession::new(document);
    let label = ro_pdf::PageLabel {
        align: std::fmt::Alignment::Right,
        side_margin: Some(25.5),
        edge_margin: Some(11.25),
        ..ro_pdf::PageLabel::default()
    };
    session
        .commit(session.model().add_page_labels(0..2, &label).unwrap())
        .unwrap();
    let saved = file.write(session.model()).unwrap();
    let (_, reopened) = open(&saved);
    for page in &reopened.pages[..2] {
        let mark = page.annotations.last().unwrap();
        assert!(mark.has_free_text());
        assert!((page.width - mark.rect.right() - 25.5).abs() < 0.6);
        assert!((page.height - mark.rect.bottom() - 11.25).abs() < 0.6);
    }
}

#[test]
fn renumber_after_reopening_and_moving_pages_keeps_the_foreign_note() {
    let (file, document) = open(&sample(false));
    let mut session = PdfSession::new(document);
    let mut label = ro_pdf::PageLabel {
        prefix: "Дело-".into(),
        start: 9,
        ..ro_pdf::PageLabel::default()
    };
    session
        .commit(session.model().add_page_labels(0..2, &label).unwrap())
        .unwrap();
    let saved = file.write(session.model()).unwrap();
    let (file, document) = open(&saved);
    let mut session = PdfSession::new(document);
    session
        .commit(session.model().move_pages(0..1, 1).unwrap())
        .unwrap();
    label.renumber = true;
    let edit = session.model().add_page_labels(0..2, &label).unwrap();
    session.commit(edit).unwrap();
    let saved = file.write(session.model()).unwrap();
    let (_, reopened) = open(&saved);
    assert_eq!(reopened.pages[0].annotations.len(), 1);
    assert_eq!(reopened.pages[0].annotations[0].contents, "Дело-9");
    assert_eq!(reopened.pages[1].annotations.len(), 2);
    assert_eq!(reopened.pages[1].annotations[0].contents, "Old Š note");
    assert_eq!(reopened.pages[1].annotations[1].contents, "Дело-10");
    assert!(
        reopened
            .add_page_labels(0..2, &label)
            .unwrap()
            .operations
            .is_empty()
    );

    // Без специального признака даже идентичная надпись не считается номером.
    let mut old = saved;
    let key = b"RustOfficePageNumber";
    for i in 0..=old.len() - key.len() {
        if old[i..].starts_with(key) {
            old[i] = b'X';
        }
    }
    let (_, reopened) = open(&old);
    assert!(reopened.add_page_labels(0..2, &label).is_err());
}
