//! Непрозрачность проверяется по бумаге под линией, включая сведённую копию.
use ro_codecs::Limits;
use ro_pdf::{Body, Caption, Ink, PdfSession, Point, Rect};
use ro_pdf_format::PdfFile;
use ro_render_pdf::Renderer;

const PDF: &[u8] = include_bytes!("../../../../fixtures/synthetic/F01.pdf");

fn ink(opacity: u8) -> Ink {
    Ink {
        strokes: vec![vec![Point { x: 90., y: 450. }, Point { x: 230., y: 450. }]],
        width: 18.,
        opacity,
    }
}

fn pixel(data: Vec<u8>) -> [u8; 4] {
    let image = Renderer::open(data.into())
        .unwrap()
        .region(0, Rect::new(149., 448., 4., 4.), 1.)
        .unwrap();
    image.pixels[0..4].try_into().unwrap()
}

#[test]
fn ink_opacity_applies_once_and_survives_flattening() {
    let (file, model) = PdfFile::open(PDF, Limits::default()).unwrap();
    let mut session = PdfSession::new(model);
    for opacity in [0, 101] {
        assert!(
            session
                .model()
                .draw(0, ink(opacity), [0; 3], Caption::default())
                .is_err()
        );
    }
    for (opacity, expected) in [(25, 191_u8), (60, 102), (100, 0)] {
        let edit = session
            .model()
            .draw(0, ink(opacity), [0; 3], Caption::default())
            .unwrap();
        session.commit(edit).unwrap();
        let data = file.write(session.model()).unwrap();
        let (saved, reopened) = PdfFile::open(data.clone(), Limits::default()).unwrap();
        let mark = &reopened.pages[0].annotations[0];
        let Body::Ink(line) = &mark.body else {
            panic!("должен остаться рисунок пером")
        };
        assert_eq!(line.opacity, opacity);
        let sample = pixel(data);
        assert!(
            sample[..3].iter().all(|v| v.abs_diff(expected) <= 2),
            "{opacity}% {sample:?}"
        );
        assert_eq!(sample[3], 255);
        assert_eq!(pixel(saved.flattened().unwrap()), sample);
        assert!(session.undo());
        assert_eq!(file.write(session.model()).unwrap(), PDF);
    }
}
