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
        let (_, reopened) = open(&saved);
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
    let (_, after) = open(&saved);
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
    let (_, reopened) = open(&file.write(session.model()).unwrap());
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
