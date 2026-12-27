//! Клавиши VBA и соответствие строк после сворачивания.
use super::GRAMMAR;
use egui::{
    Event, Id, Key, Modifiers, Rect,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};
use ro_code_view::{CodeView, Marks};
use ro_i18n::Language;
use ro_stage::{Stage, click, key};
use ro_view_kit::{Kit, code::Indent};

struct Desk {
    stage: Stage,
    kit: Kit,
    view: CodeView,
    id: Id,
    text: String,
}

impl Desk {
    fn new(text: &str) -> Self {
        let mut d = Self {
            stage: Stage::new(700., 480.),
            kit: Kit::without_fonts(Language::Russian),
            view: CodeView::default(),
            id: Id::unique("VBA-test"),
            text: text.into(),
        };
        d.send(vec![]);
        d
    }
    fn send(&mut self, events: Vec<Event>) -> Option<usize> {
        let mut margin = None;
        for events in [events, vec![]] {
            self.stage.frame(events, |ui| {
                let marks = Marks {
                    stops: &[4],
                    ..Default::default()
                };
                let result =
                    self.view
                        .edit(ui, &self.kit, self.id, &mut self.text, &GRAMMAR, &marks);
                margin = margin.or(result.margin);
            });
        }
        margin
    }
    fn cursor(&mut self, at: usize) {
        let mut state = TextEditState::load(&self.stage.ctx, self.id).unwrap_or_default();
        let pos = CCursor::new(at);
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(pos, pos)));
        state.store(&self.stage.ctx, self.id);
        self.stage.ctx.memory_mut(|m| m.request_focus(self.id));
        self.send(vec![]);
    }
    fn rect(&self, line: usize) -> Rect {
        let t = self.stage.text_shape(&self.text).unwrap();
        t.galley.rows[line - 1].rect().translate(t.pos.to_vec2())
    }
    fn fold(&mut self) {
        self.send(key(Key::OpenBracket, Modifiers::COMMAND | Modifiers::ALT));
        assert_eq!(self.rect(2).height(), 0.);
    }
}

#[test]
fn shortcuts_keep_breakpoints_on_physical_lines_and_protect_hidden_text() {
    let source = "Sub Пример()\n    MsgBox \"да\"\nEnd Sub\nSub NextExample()\nEnd Sub";
    let mut d = Desk::new(source);
    let at = "Sub Пример()".chars().count();
    d.cursor(at);
    d.fold();
    let next = d.rect(4);
    let number = d.stage.find("4").unwrap();
    assert!((next.center().y - number.center().y).abs() < 4.);
    assert_eq!(d.send(click(number.center().x, number.center().y)), Some(4));
    d.cursor(at);
    d.send(key(Key::Delete, Modifiers::NONE));
    assert!(d.rect(2).height() > 0.);
    assert_eq!(d.text, source);
    d.fold();
    d.cursor(source[..source.find("Sub Next").unwrap()].chars().count());
    d.send(key(Key::Backspace, Modifiers::NONE));
    assert!(d.rect(2).height() > 0.);
    assert_eq!(d.text, source);
    d.cursor(0);
    d.fold();
    d.view.reveal(2);
    d.send(vec![]);
    assert!(d.rect(2).height() > 0.);
    assert_eq!(d.text, source);
}

#[test]
fn active_line_is_visible_on_a_tinted_macro_panel() {
    use egui::Shape;
    use ro_view_kit::Colors;
    let mut d = Desk::new("Sub Report()\nEnd Sub");
    d.kit.code.tinted = true;
    d.cursor(0);
    for colors in [Colors::light(), Colors::dark(), Colors::contrast()] {
        d.kit.colors = colors;
        let mut output = d.stage.ctx.run_ui(Default::default(), |ui| {
            d.view
                .edit(ui, &d.kit, d.id, &mut d.text, &GRAMMAR, &Marks::default());
        });
        output.textures_delta.clear();
        let band = d.kit.code.band(&colors);
        assert_ne!(band, colors.surface);
        assert!(output.shapes.iter().any(|s| {
            let Shape::Vec(group) = &s.shape else {
                return false;
            };
            matches!(&group[..], [Shape::Rect(field), Shape::Rect(row), ..]
                if field.fill == colors.surface && row.fill == band
                && row.rect.width() == field.rect.width() && row.rect.height() > 0.)
        }));
        assert!(output.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Rect(r) if r.fill == band && r.rect.width() < 150.)
        }));
    }
}

#[test]
fn plain_and_indented_enter_both_work() {
    for (source, after) in [("End Sub", "\n"), ("Sub Пример()", "\n  ")] {
        let mut d = Desk::new(source);
        d.kit.code.indent = Indent::Two;
        d.cursor(source.chars().count());
        d.send(key(Key::Enter, Modifiers::NONE));
        assert_eq!(d.text, format!("{source}{after}"));
    }
}
