//! Место рисунков и формул в строке.

use egui::{Event, Pos2, Rect};
use ro_i18n::Language;
use ro_stage::{Stage, click};
use ro_view_kit::Kit;
use ro_writer::{
    Alignment, Document, Equation, Fragment, InlineObject, ObjectKind, Paragraph, ParagraphId,
    TextFormat, WriterSession,
};
use ro_writer_view::WriterView;

/// Точек экрана в пункте при масштабе 100 %.
const PIXELS: f32 = 4.0 / 3.0;
/// Ширина строки на странице A4 с обычными полями.
const LINE: f32 = 467.75 * PIXELS;

struct Desk {
    stage: Stage,
    kit: Kit,
    view: WriterView,
    session: WriterSession,
}

impl Desk {
    /// Абзацы из трёх частей: текст, объект и снова текст.
    fn new(parts: &[(&str, InlineObject, &str)]) -> Self {
        let paragraphs = parts.iter().zip(0..).map(|((before, object, after), id)| {
            let mut content = Fragment::plain(before, TextFormat::default());
            content.push_object(object.clone(), TextFormat::default());
            content.push_text(after, TextFormat::default());
            let mut paragraph = Paragraph::new(ParagraphId(id), "");
            paragraph.content = content;
            paragraph
        });
        let mut desk = Self {
            stage: Stage::new(1000.0, 1400.0),
            kit: Kit::new(Language::Russian),
            view: WriterView::default(),
            session: WriterSession::new(Document::from_paragraphs(paragraphs.collect())),
        };
        desk.send(Vec::new());
        desk
    }

    fn send(&mut self, events: Vec<Event>) {
        let (kit, view, session) = (&mut self.kit, &mut self.view, &mut self.session);
        self.stage.frame(events, |ui| {
            let shown = view.show(ui, kit, session, 1.0, true, &|_| None);
            assert_eq!(shown.error, None);
        });
    }

    /// Куда встаёт каретка после щелчка.
    fn caret_at(&mut self, place: Pos2) -> (u32, usize) {
        self.send(click(place.x, place.y));
        let head = self.session.selection().head;
        (head.paragraph.0, head.offset)
    }

    /// Щелчки у краёв нарисованного объекта ставят каретку до и после него.
    fn check(&mut self, paragraph: u32, drawn: Rect, before: &str) {
        let (left, right) = (drawn.left_center(), drawn.right_center());
        let inset = egui::vec2(4.0, 0.0);
        let start = before.len();
        assert_eq!(self.caret_at(left + inset), (paragraph, start));
        let end = start + ro_writer::OBJECT.len_utf8();
        assert_eq!(self.caret_at(right - inset), (paragraph, end));
    }
}

#[test]
fn objects_are_drawn_where_they_stand() {
    let formula = |text: &str| InlineObject::new(ObjectKind::Math, text);
    let picture = |name: &str, width: f32| InlineObject {
        size: Some((width, 60.0)),
        ..InlineObject::new(ObjectKind::Image, name)
    };
    let long = "Слово за словом до самого края страницы ";
    let parts = [
        ("", formula("a/b"), ""),
        ("", formula("c+d+e"), " в начале"),
        ("Доля ", formula("x=y"), " в середине"),
        ("", picture("первый", 240.0), ""),
        ("Снимок ", picture("второй", 240.0), " в середине"),
        // Рисунок не помещается рядом с текстом и переходит на новую строку.
        (long, picture("третий", 400.0), " и дальше"),
    ];
    let mut desk = Desk::new(&parts);
    let mut bottom = 0.0;
    for (number, (before, object, _)) in (0..).zip(&parts) {
        let drawn = match object.size {
            None => desk.stage.find(&object.label).unwrap(),
            Some((width, height)) => {
                // Вместо недоступного рисунка в его рамке стоит пояснение.
                let note = "Формат рисунка не показывается. В файле он сохранится.";
                let note = desk.stage.find(&format!("{}\n{note}", object.label));
                Rect::from_center_size(note.unwrap().center(), egui::vec2(width, height) * PIXELS)
            }
        };
        match object.size {
            None => desk.check(number, drawn, before),
            // Щелчок по рисунку выделяет его целиком.
            Some(_) => {
                let place = drawn.center();
                desk.send(click(place.x, place.y));
                let own = *desk.session.selection();
                let ends = [own.anchor, own.head].map(|own| (own.paragraph.0, own.offset));
                let end = before.len() + ro_writer::OBJECT.len_utf8();
                assert_eq!(ends, [(number, before.len()), (number, end)]);
            }
        }
        // Объект задаёт высоту своей строки и не заходит на соседние.
        assert!(drawn.top() >= bottom, "{}: {drawn:?}", object.label);
        bottom = drawn.bottom();
    }
}

#[test]
fn equation_is_drawn_beside_the_text() {
    let equation = |text: &str| InlineObject::math(Equation::parse(text).unwrap());
    let alone = InlineObject {
        block: Some(Alignment::Center),
        ..equation(r"\frac{m}{n}")
    };
    let wide = "k+".repeat(60) + "w";
    let parts = [
        ("Доля ", equation(r"\frac{a}{b}"), " в тексте"),
        ("", alone, ""),
        ("", equation(&wide), ""),
    ];
    let mut desk = Desk::new(&parts);
    let at = |desk: &Desk, text: &str| desk.stage.find(text).unwrap();
    // Текст строки приходится на середину дроби.
    let line = desk.stage.find("Доля \u{A0} в тексте").unwrap();
    let (top, bottom) = (at(&desk, "a"), at(&desk, "b"));
    assert!((line.center().y - (top.bottom() + bottom.top()) / 2.0).abs() < 4.0);
    assert!(top.top() < line.top() + 4.0 && bottom.bottom() > line.center().y);
    // Слишком широкая уменьшается до ширины строки.
    let (first, last) = (at(&desk, "k"), at(&desk, "w"));
    assert!((first.left() - line.left()).abs() < 4.0);
    assert!(last.right() < line.left() + LINE && last.height() < top.height());
    // Формула отдельной строкой стоит посередине между полями.
    let middle = line.left() + LINE / 2.0;
    assert!((at(&desk, "m").center().x - middle).abs() < 4.0);
    assert_eq!(desk.caret_at(bottom.left_center()), (0, "Доля ".len()));
}

#[test]
fn selected_picture_resizes_with_corner_and_undo() {
    let image = InlineObject {
        size: Some((180., 90.)),
        ..InlineObject::new(ObjectKind::Image, "Фото")
    };
    let mut desk = Desk::new(&[("", image, "")]);
    let label = "Фото\nФормат рисунка не показывается. В файле он сохранится.";
    let center = desk.stage.find(label).unwrap().center();
    desk.send(click(center.x, center.y));
    desk.send(vec![]);
    let size = |desk: &Desk| {
        desk.session
            .model()
            .image_size(desk.session.selection())
            .unwrap()
    };
    for (w, next) in [(180., 120.), (120., 210.)] {
        let from = center + egui::vec2(w - 90., w / 2. - 45.) * PIXELS;
        let to = from + egui::vec2(next - w, 0.) * PIXELS;
        desk.send(ro_stage::press(from.x, from.y));
        desk.send(ro_stage::drag(to.x, to.y));
        assert_eq!(size(&desk), (w, w / 2.));
        desk.send(ro_stage::release(to.x, to.y));
        assert_eq!(size(&desk), (next, next / 2.));
        desk.send(vec![]);
    }
    assert!(desk.session.undo());
    assert_eq!(size(&desk), (120., 60.));
}
