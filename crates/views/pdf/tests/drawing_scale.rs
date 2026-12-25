//! Читаем настоящие словари PDF, затем проверяем подсказку и калибровку.

use std::fmt::Write as _;

use ro_codecs::Limits;
use ro_pdf::{DrawingScale, PdfSession};
use ro_pdf_format::{PageFrame, PdfFile};
use ro_pdf_view::Measurement;

fn open(viewports: &str, ratio: &str, label: &str) -> (PdfFile, PdfSession) {
    let line = format!("BT /F 10 Tf 30 180 Td ({label}) Tj ET");
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Count 1/Kids[3 0 R]>>".into(),
        format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Resources<</Font<</F 4 0 R>>>>/Contents 5 0 R{viewports}>>"
        ),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
        format!("<</Length {}>>\nstream\n{line}\nendstream", line.len()),
        "<</Type/Viewport/BBox[0 0 300 400]/Measure 7 0 R>>".into(),
        format!("<</Type/Measure/Subtype/RL/R({ratio})>>"),
    ];
    let mut output = String::from("%PDF-1.6\n");
    let mut table = String::from("xref\n0 8\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        writeln!(table, "{:010} 00000 n ", output.len()).unwrap();
        write!(output, "{} 0 obj\n{body}\nendobj\n", index + 1).unwrap();
    }
    let start = output.len();
    write!(
        output,
        "{table}trailer\n<</Size 8/Root 1 0 R>>\nstartxref\n{start}\n%%EOF"
    )
    .unwrap();
    let (file, doc) = PdfFile::open(output.into_bytes(), Limits::default()).unwrap();
    (file, PdfSession::new(doc))
}

#[test]
fn metadata_is_a_preview_until_explicitly_applied() {
    let mut ruler = Measurement::default();
    for (ratio, expected) in [
        ("1:50", 50.),
        ("1 cm = 2 m", 200.),
        ("1 mm = 100 mm", 100.),
        ("2.5 cm = 1 m", 40.),
        ("2:1", 0.5),
        ("1 in = 10 ft", 120.),
    ] {
        ruler.reset();
        let (file, mut session) = open("/VP[6 0 R]", ratio, "Drawing");
        let before = session.revision();
        let DrawingScale::Ratio(hint) = ruler.scale_hint(&session) else {
            panic!("{ratio}")
        };
        assert!((hint - expected).abs() < 1e-8, "{ratio}");
        assert_eq!(ruler.ratio(), 1.);
        assert!(!ruler.is_calibrated());
        ruler.use_sheet_scale(&session);
        assert!((ruler.ratio() - expected).abs() < 1e-8);
        assert_eq!(session.revision(), before);
        assert_eq!(file.write(session.model()).unwrap(), file.bytes().as_ref());
        session
            .commit(session.model().turn_pages(0..1, 1).unwrap())
            .unwrap();
        let bytes = file.write(session.model()).unwrap();
        let (_, again) = PdfFile::open(bytes, Limits::default()).unwrap();
        assert_eq!(again.pages[0].drawing_scale, DrawingScale::Ratio(hint));
    }
}

#[test]
fn conflicting_labels_viewports_or_axes_require_manual_calibration() {
    let mut ruler = Measurement::default();
    for (vp, ratio, label) in [
        ("/VP[6 0 R]", "1:50", "Scale 1:100"),
        ("/VP[6 0 R]", "1:50", "Scale: 1:100"),
        ("/UserUnit 2/VP[6 0 R]", "1:50", "Scale 1:50"),
        ("/VP[<</Measure<</R(1:50)/CYX 2>>>>]", "", ""),
        (
            "/VP[<</BBox[700 800 720 810]/Measure<</R(1:50)>>>>]",
            "",
            "",
        ),
        ("/VP[6 0 R]", "1:50", "Scale 1:0"),
        ("/VP[6 0 R <</Measure<</R(1:100)>>>>]", "1:50", ""),
        ("/VP[6 0 R null]", "1:50", ""),
        (
            "/VP[<</Measure<</Subtype/GEO/R(1:50)>>>>]",
            "",
            "Scale 1:50",
        ),
        ("/VP[<</Measure<</R(1:50)/X[<</U(mm)/C 1>>]>>>>]", "", ""),
        ("/VP[6 0 R]", "1 cm = 30", "Scale 1:30"),
        ("/VP[6 0 R]", "1:0", ""),
        ("/VP[6 0 R]", "1:50 or 1:100", ""),
        ("/VP[6 0 R]", "1 nautical mile = 3 ft", ""),
    ] {
        let (_, session) = open(vp, ratio, label);
        assert_eq!(
            ruler.scale_hint(&session),
            DrawingScale::Manual,
            "{vp} {ratio} {label}"
        );
        ruler.use_sheet_scale(&session);
        assert!(!ruler.is_calibrated());
    }
    let (_, session) = open(
        "/VP[6 0 R <</Measure<</R(1:200)>>>>]",
        "1 cm = 2 m",
        "Scale 1:200",
    );
    assert_eq!(ruler.suggested_scale(&session), Some(200));
    let (_, session) = open(
        "/VP[<</Measure<</R(1 cm = 2 m)/X[<</U(m)/C 0.070556>>]>>>>]",
        "",
        "Scale 1:200",
    );
    assert_eq!(ruler.suggested_scale(&session), Some(200));
}

#[test]
fn fitting_a_drawing_invalidates_its_printed_label() {
    let (file, session) = open("", "", "Scale 1:50");
    let mut ruler = Measurement::default();
    assert_eq!(ruler.suggested_scale(&session), Some(50));
    let bytes = file.reframe(&[(0, PageFrame::Fit(150., 200.))]).unwrap();
    let (_, doc) = PdfFile::open(bytes, Limits::default()).unwrap();
    assert!(doc.pages[0].plain_text().contains("Scale 1:50"));
    let session = PdfSession::new(doc);
    assert_eq!(ruler.scale_hint(&session), DrawingScale::Resized);
    assert_eq!(ruler.suggested_scale(&session), None);

    let (file, _) = open("/VP[6 0 R]", "1:50", "");
    assert!(file.reframe(&[(0, PageFrame::Fit(150., 200.))]).is_err());
}
