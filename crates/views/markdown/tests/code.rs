//! Реальные события поля ввода и видимые строки.
use egui::{Event, Key, Modifiers};
use ro_i18n::Language;
use ro_markdown::{CodeLanguage as Lang, MarkdownSession, Selection, Source, Syntax};
use ro_markdown_view::{MarkdownView, Mode};
use ro_stage::{Stage, click, key, text};
use ro_view_kit::{Kit, code::Indent};

#[test]
fn theme_paints_both_brackets_full_row_indent_guides_and_whitespace() {
    use egui::{Context, Shape};
    use ro_view_kit::Colors;
    let text = "  \tprint(')') # (";
    let mut session =
        MarkdownSession::new(Source::new(text).with_syntax(Syntax::Code(Lang::Python)));
    let mut view = MarkdownView::new(Mode::Source);
    let mut kit = Kit::without_fonts(Language::Russian);
    let ctx = Context::default();
    for (colors, zoom) in [
        (Colors::light(), 1.),
        (Colors::dark(), 1.5),
        (Colors::contrast(), 2.),
    ] {
        kit.colors = colors;
        kit.code.tinted = true;
        for enabled in [false, true] {
            kit.code.guides = enabled;
            kit.code.whitespace = enabled;
            kit.code.indent = Indent::Two;
            let at = if enabled {
                text.find('(')
            } else {
                text.rfind('(')
            }
            .unwrap();
            session.select(Selection::caret(at));
            let mut out = ctx.run_ui(Default::default(), |ui| {
                view.show(ui, &mut kit, &mut session, zoom, true, None);
            });
            out.textures_delta.clear();
            let (mut band, mut brackets, mut dots, mut lines) = (0, 0, 0, 0);
            for shape in out.shapes {
                match shape.shape {
                    Shape::Rect(r) if r.fill == kit.code.band(&colors) && r.rect.width() > 300. => {
                        band += 1
                    }
                    Shape::Rect(r)
                        if r.stroke.color == kit.code.accent(&colors) && r.stroke.width > 0. =>
                    {
                        brackets += 1
                    }
                    Shape::Circle(_) => dots += 1,
                    Shape::LineSegment { .. } => lines += 1,
                    _ => {}
                }
            }
            assert_eq!(band, 1);
            assert_eq!(brackets, if enabled { 2 } else { 0 });
            assert_eq!(dots, if enabled { 4 } else { 0 });
            assert_eq!(lines, if enabled { 5 } else { 0 });
            assert_eq!(session.model().text(), text);
        }
    }
}

struct Desk {
    stage: Stage,
    kit: Kit,
    view: MarkdownView,
    session: MarkdownSession,
    zoom: f32,
}

impl Desk {
    fn new(source: &str, lang: Lang) -> Self {
        let mut desk = Self {
            stage: Stage::new(900., 540.),
            kit: Kit::without_fonts(Language::Russian),
            view: MarkdownView::new(Mode::Source),
            session: MarkdownSession::new(Source::new(source).with_syntax(Syntax::Code(lang))),
            zoom: 1.,
        };
        desk.send(Vec::new());
        desk.send(click(300., 18.));
        desk
    }
    fn send(&mut self, events: Vec<Event>) {
        for events in [events, Vec::new()] {
            self.stage.frame(events, |ui| {
                let shown =
                    self.view
                        .show(ui, &mut self.kit, &mut self.session, self.zoom, true, None);
                assert!(shown.error.is_none());
            });
        }
    }
    fn key(&mut self, k: Key) {
        self.send(key(k, Modifiers::NONE));
    }
    fn source(&self) -> &str {
        self.session.model().text()
    }
    fn fold(&mut self) {
        self.send(key(Key::OpenBracket, Modifiers::COMMAND | Modifiers::ALT));
    }
}

#[test]
fn keyboard_folds_and_reveals_nested_code_with_search_and_zoom() {
    let source = "def имя():\r\n  if x:\r\n    print('да')\r\n  pass\r\nend";
    let mut d = Desk::new(source, Lang::Python);
    assert_eq!(d.view.detected_indent(), Indent::Two);
    let at = source.find("да").unwrap();
    d.session
        .select(Selection::caret(source.find("if").unwrap()));
    d.fold();
    assert!(d.view.has_folds());
    assert!(!d.stage.text().contains("print"));
    d.session.select(Selection::caret(0));
    d.fold();
    assert!(!d.stage.text().contains("pass"));
    d.zoom = 1.5;
    d.send(Vec::new());
    assert!(!d.stage.text().contains("pass"));
    assert!(d.stage.text().contains("end"));
    d.session.select(Selection {
        anchor: at,
        head: at + "да".len(),
    });
    d.send(Vec::new());
    assert!(!d.view.has_folds());
    assert!(d.stage.text().contains("print"));
    d.send(text("нет"));
    assert_eq!(d.source(), source.replace("да", "нет"));
    d.session.undo();
    assert_eq!(d.source(), source);
}

#[test]
fn indentation_and_fold_controls_are_shared_by_every_code_profile() {
    for (langs, header) in [
        (&[Lang::Python][..], "if ready:"),
        (
            &[
                Lang::Java,
                Lang::Kotlin,
                Lang::JavaScript,
                Lang::TypeScript,
                Lang::C,
                Lang::Cpp,
                Lang::Rust,
                Lang::CSharp,
                Lang::Go,
                Lang::Swift,
            ][..],
            "if (ok) {",
        ),
        (&[Lang::Shell][..], "if test -f foo; then"),
        (&[Lang::Sql][..], "BEGIN"),
        (&[Lang::Json][..], "{"),
        (&[Lang::Yaml][..], "root:"),
        (&[Lang::Toml][..], "items = ["),
    ] {
        for &lang in langs {
            let mut d = Desk::new(header, lang);
            d.kit.code.indent = Indent::Two;
            d.session.select(Selection::caret(header.len()));
            d.key(Key::Enter);
            d.send(text("42"));
            assert_eq!(d.source(), format!("{header}\n  42"), "{lang:?}");
            d.session.select(Selection::caret(0));
            d.fold();
            assert!(d.view.has_folds(), "{lang:?}");
            d.view.unfold_all();
            assert!(!d.view.has_folds());
        }
    }
}

#[test]
fn gutter_click_and_delete_cannot_remove_hidden_lines() {
    let source = "fn f() {\n    test();\n}\nnext";
    let mut d = Desk::new(source, Lang::Rust);
    let original = d.session.revision();
    let top = d.stage.find("fn f() {").unwrap();
    let arrow = click(top.left() - 13., top.center().y);
    d.send(arrow.clone());
    assert!(d.view.has_folds());
    assert!(!d.stage.text().contains("test()"));
    d.session
        .select(Selection::caret(source.find('\n').unwrap()));
    d.key(Key::ArrowRight);
    assert_eq!(d.session.selection().head, source.find("next").unwrap());
    d.key(Key::Backspace);
    assert!(!d.view.has_folds());
    d.send(arrow.clone());
    d.key(Key::ArrowLeft);
    assert_eq!(d.session.selection().head, source.find('\n').unwrap());
    d.key(Key::Delete);
    assert!(!d.view.has_folds());
    assert_eq!(d.session.revision(), original);
    assert_eq!(d.source(), source);
}

#[test]
fn folding_file_tail_keeps_last_visible_line_for_down_and_click() {
    let source = "def f():\n\tpass";
    let mut d = Desk::new(source, Lang::Python);
    d.session.select(Selection::caret(0));
    d.fold();
    d.key(Key::ArrowDown);
    d.send(click(200., 500.));
    assert!(d.view.has_folds());
    assert_eq!(d.session.selection().head, source.find('\n').unwrap());
    d.send(key(Key::CloseBracket, Modifiers::COMMAND | Modifiers::ALT));
    assert!(!d.view.has_folds());
}

#[test]
fn enter_tab_backspace_and_closing_brace_share_the_chosen_step() {
    for step in [Indent::Two, Indent::Four, Indent::Tab] {
        let mut d = Desk::new("fn f() {", Lang::Rust);
        d.session.select(Selection::caret(d.source().len()));
        d.kit.code.indent = step;
        d.key(Key::Enter);
        let once = format!("fn f() {{\n{}", step.step());
        assert_eq!(d.source(), once);
        d.key(Key::Tab);
        assert_eq!(d.source(), format!("{once}{}", step.step()));
        d.key(Key::Backspace);
        assert_eq!(d.source(), once);
        d.send(text("}"));
        assert_eq!(d.source(), "fn f() {\n}");
        d.session.undo();
        assert_eq!(d.source(), once);
    }
}
