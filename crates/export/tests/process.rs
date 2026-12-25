//! Копия меняет только выбранные листы.
use ro_codecs::Limits;
use ro_documents::{OpenDocument, OpenOptions};
use ro_export::{ExportError, Format, Order, PdfProcess, Source, export};
use ro_i18n::Language;
use ro_pdf_format::{PageFrame, PdfFile};
use ro_tasks::Cancel;
use std::sync::Arc;

const PDF: &[u8] = include_bytes!("../../../fixtures/synthetic/F01.pdf");

fn process(action: &str, pages: &str) -> Result<Vec<u8>, ExportError> {
    let doc = OpenDocument::open(PDF.to_vec(), &OpenOptions::default())?;
    let order = Order {
        process: Some(action.parse()?),
        pages: Some(pages.parse()?),
        ..Order::new(Format::Pdf, Language::Russian)
    };
    let source = Source::new(doc, None, Arc::new(|_, _| None));
    let outcome = export(source, &order, &Cancel::new(), &|_, _| {})?;
    assert_eq!(
        outcome.before_compression,
        action.starts_with("compress:").then_some(PDF.len())
    );
    Ok(outcome.files.into_iter().next().unwrap().bytes)
}

#[test]
fn crop_keeps_searchable_text_and_other_pages() {
    let (_, source) = PdfFile::open(PDF, Limits::default()).unwrap();
    let bytes = process("crop:2,3,4,5", "1").unwrap();
    let (_, output) = PdfFile::open(bytes, Limits::default()).unwrap();
    assert_eq!(output.pages[1..], source.pages[1..]);
    let first = &output.pages[0];
    assert!(first.plain_text().contains("Delivery report"));
    assert!((first.width - source.pages[0].width + 6. * 72. / 25.4).abs() < 0.01);
    assert!((first.height - source.pages[0].height + 8. * 72. / 25.4).abs() < 0.01);
}

#[test]
fn fit_preserves_text_and_rotation() {
    let (file, doc) = PdfFile::open(PDF, Limits::default()).unwrap();
    let result = file.reframe(&[(0, PageFrame::Fit(300., 420.))]).unwrap();
    let (_, after) = PdfFile::open(result, Limits::default()).unwrap();
    assert_eq!((after.pages[0].width, after.pages[0].height), (300., 420.));
    assert_eq!(doc.pages[0].plain_text(), after.pages[0].plain_text());
}

#[test]
fn rotate_crop_and_fit_preserve_original_orientation_and_origin() {
    let (file, doc) = PdfFile::open(PDF, Limits::default()).unwrap();
    let mut session = ro_pdf::PdfSession::new(doc);
    session
        .commit(session.model().turn_pages(0..1, 1).unwrap())
        .unwrap();
    let (rotated, original) =
        PdfFile::open(file.write(session.model()).unwrap(), Limits::default()).unwrap();
    let first = &original.pages[0];
    let area = ro_pdf::Rect::new(12., 18., first.width - 26., first.height - 42.);
    let cropped = rotated.reframe(&[(0, PageFrame::Crop(area))]).unwrap();
    let (file, doc) = PdfFile::open(cropped, Limits::default()).unwrap();
    let after = &doc.pages[0];
    assert_eq!(after.rotation, 90);
    assert!((first.text[0].rect.x - after.text[0].rect.x - 12.).abs() < 0.01);
    assert!((first.text[0].rect.y - after.text[0].rect.y - 18.).abs() < 0.01);
    let result = file.reframe(&[(0, PageFrame::Fit(420., 300.))]).unwrap();
    let (_, doc) = PdfFile::open(result, Limits::default()).unwrap();
    let after = &doc.pages[0];
    assert_eq!(
        (after.width, after.height, after.rotation),
        (420., 300., 90)
    );
    assert_eq!(after.plain_text(), first.plain_text());
}

#[test]
fn split_adds_facing_pages_without_changing_neighbors() {
    let (source, doc) = PdfFile::open(PDF, Limits::default()).unwrap();
    let bytes = process("split:40", "2").unwrap();
    let (out, after) = PdfFile::open(bytes, Limits::default()).unwrap();
    assert_eq!(after.pages.len(), doc.pages.len() + 1);
    assert_eq!(after.pages[0].plain_text(), doc.pages[0].plain_text());
    assert_eq!(after.pages[3].plain_text(), doc.pages[2].plain_text());
    assert!((after.pages[1].width - 238.).abs() < 0.01);
    assert!((after.pages[2].width - 357.).abs() < 0.01);
    assert_ne!(after.pages[1].images, after.pages[2].images);
    let scan = source.extract_scan(&doc.pages[1]).unwrap();
    let left = out.extract_scan(&after.pages[1]).unwrap();
    let right = out.extract_scan(&after.pages[2]).unwrap();
    let (w, h) = scan.size();
    assert_eq!(
        (
            left.size().0 + right.size().0,
            left.size().1,
            right.size().1
        ),
        (w, h, h)
    );
    for (row, (l, r)) in scan.rgba().chunks_exact(w as usize * 4).zip(
        left.rgba()
            .chunks_exact(left.size().0 as usize * 4)
            .zip(right.rgba().chunks_exact(right.size().0 as usize * 4)),
    ) {
        assert_eq!(l, &row[..l.len()]);
        assert_eq!(r, &row[l.len()..]);
    }
}

#[test]
fn filters_cannot_reveal_hidden_scan_margins() {
    let bytes = process("crop:15,2,1,1", "2").unwrap();
    let (file, doc) = PdfFile::open(bytes, Limits::default()).unwrap();
    assert!(file.extract_image(&doc.pages[1], 0).is_ok());
    assert!(file.extract_scan(&doc.pages[1]).is_err());
}

#[test]
fn redacting_one_leaf_keeps_only_the_other_half_on_its_neighbor() {
    let bytes = process("split:50", "2").unwrap();
    let (file, doc) = PdfFile::open(bytes, Limits::default()).unwrap();
    let right = file.extract_scan(&doc.pages[2]).unwrap();
    let area = doc.pages[1].bounds();
    let mut session = ro_pdf::PdfSession::new(doc);
    session
        .commit(
            session
                .model()
                .redact(1, area, ro_pdf::Caption::default())
                .unwrap(),
        )
        .unwrap();
    let (out, after) =
        PdfFile::open(file.write(session.model()).unwrap(), Limits::default()).unwrap();
    let remaining = out.extract_image(&after.pages[2], 0).unwrap();
    assert_eq!(remaining.size(), right.size());
    assert_eq!(remaining.rgba(), right.rgba());
    assert!(after.pages[1].images.is_empty());
}

#[test]
fn scans_reopen_in_place_and_text_pages_are_rejected() {
    let (_, doc) = PdfFile::open(PDF, Limits::default()).unwrap();
    for action in ["color", "mono", "clean:10,10,10,10", "compress:65"] {
        assert!(process(action, "1-2").is_err());
        let bytes = process(action, "2").unwrap();
        let (file, after) = PdfFile::open(bytes, Limits::default()).unwrap();
        assert_eq!(after.pages.len(), doc.pages.len());
        assert_eq!(after.pages[1].images, doc.pages[1].images);
        let image = file.extract_image(&after.pages[1], 0).unwrap();
        if action == "mono" {
            assert!(
                image
                    .rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [255; 4] || *p == [0, 0, 0, 255])
            );
        }
    }
}

#[test]
fn rejects_empty_and_out_of_bounds_requests() {
    for s in [
        "crop:0,0,0,0",
        "crop:-1,2,3,4",
        "clean:4",
        "size:0,50",
        "split:NaN",
        "split:100",
        "compress:0",
        "compress:111",
        "color:",
    ] {
        assert!(s.parse::<PdfProcess>().is_err(), "{s}");
    }
    assert!(process("crop:500,0,0,5", "1").is_err());
    assert!(process("color", "10").is_err());
}

#[test]
fn perspective_validates_the_four_ordered_corners() {
    let valid = "perspective:4, 3.5,96,6,97,96,3,95";
    assert_eq!(
        valid.parse::<PdfProcess>().unwrap(),
        PdfProcess::Perspective([4., 3.5, 96., 6., 97., 96., 3., 95.])
    );
    for bad in [
        "0,0,100,0,100,100,0",
        "0,0,100,0,100,100,0,100,20",
        "NaN,0,100,0,100,100,0,100",
        "0,0,inf,0,100,100,0,100",
        "-1,0,100,0,100,100,0,100",
        "0,0,101,0,100,100,0,100",
        "0,0,100,0,100,0,0,100",
        "0,0,100,0,50,50,0,100",
        "0,0,100,0,40,40,0,100",
        "0,0,100,100,100,0,0,100",
        "0,0,0,100,100,100,100,0",
        "100,0,100,100,0,100,0,0",
    ] {
        assert!(
            format!("perspective:{bad}").parse::<PdfProcess>().is_err(),
            "{bad}"
        );
    }
    assert!(
        PdfProcess::Perspective([0., 0., 100., 0., 40., 40., 0., 100.])
            .validate()
            .is_err()
    );
}

#[test]
fn perspective_keeps_other_pages_and_the_scan_resolution() {
    let (source, before) = PdfFile::open(PDF, Limits::default()).unwrap();
    let raster = source.extract_scan(&before.pages[1]).unwrap();
    let action = "perspective:12,3,94,5,99,97,4,91";
    assert!(process(action, "1-2").is_err());
    let bytes = process(action, "2").unwrap();
    let (file, after) = PdfFile::open(bytes, Limits::default()).unwrap();
    assert_eq!(before.pages.len(), after.pages.len());
    assert_eq!(before.pages[0], after.pages[0]);
    assert_eq!(before.pages[2..], after.pages[2..]);
    let page = &after.pages[1];
    assert_eq!(before.pages[1].bounds(), page.bounds());
    assert_eq!(before.pages[1].images, page.images);
    assert_eq!(file.extract_scan(page).unwrap().size(), raster.size());
    let bytes = process("perspective:0,0,100,0,100,100,0,100", "2").unwrap();
    let (file, after) = PdfFile::open(bytes, Limits::default()).unwrap();
    let identity = file.extract_scan(&after.pages[1]).unwrap();
    assert_eq!(identity.rgba(), raster.rgba());
}

#[test]
fn book_requires_a_spine_and_a_nonzero_bounded_bend() {
    for (text, right, bend) in [
        ("book:left,8", false, 8.),
        ("book:right, -4.5", true, -4.5),
        ("book:right,15", true, 15.),
        ("book:left,-0.1", false, -0.1),
    ] {
        assert_eq!(
            text.parse::<PdfProcess>().unwrap(),
            PdfProcess::Book { right, bend }
        );
    }
    for bad in [
        "book",
        "book:",
        "book:8",
        "book:middle,1",
        "book:right,0",
        "book:left,-0",
        "book:left,0.01",
        "book:right,-15.1",
        "book:left,16",
        "book:right,1,2",
        "book:left,NaN",
        "book:right,inf",
        "book:left,",
    ] {
        assert!(bad.parse::<PdfProcess>().is_err(), "{bad}");
    }
    let invalid = PdfProcess::Book {
        right: true,
        bend: f32::NAN,
    };
    assert!(invalid.validate().is_err());
    assert_eq!(invalid.book_source_y(0.5, 0.5), None);
}

#[test]
fn book_reopens_with_spine_corrected_and_other_pages_intact() {
    let (source, before) = PdfFile::open(PDF, Limits::default()).unwrap();
    let raster = source.extract_scan(&before.pages[1]).unwrap();
    let action = "book:left,8";
    assert!(process(action, "1-2").is_err());
    assert!(process(action, "3").is_err());
    let bytes = process(action, "2").unwrap();
    let (file, after) = PdfFile::open(bytes, Limits::default()).unwrap();
    assert_eq!(before.pages[0], after.pages[0]);
    assert_eq!(before.pages[2..], after.pages[2..]);
    let page = &after.pages[1];
    assert_eq!(before.pages[1].bounds(), page.bounds());
    assert_eq!(before.pages[1].images, page.images);
    let output = file.extract_scan(page).unwrap();
    assert_eq!(output.size(), raster.size());
    assert_ne!(output, raster);
    let width = output.size().0 as usize;
    for (old, new) in raster
        .rgba()
        .chunks_exact(width * 4)
        .zip(output.rgba().chunks_exact(width * 4))
    {
        let boundary = width / 2 * 4;
        assert_eq!(&old[boundary..], &new[boundary..]);
    }
}
