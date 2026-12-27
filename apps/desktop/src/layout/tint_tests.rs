use crate::{App, Start};
use egui::text::ByteIndex;
use egui::{Color32, Context, RawInput, Rect, Shape, pos2, vec2};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_shell::{Panel, Theme};
use ro_view_kit::{Colors, KindColor};

fn window(ctx: &Context) -> App {
    let start = Start {
        folder: None,
        language: Language::Russian,
        files: Vec::new(),
        has_system_clipboard: false,
    };
    App::new(ctx, start)
}

fn frame(ctx: &Context, app: &mut App) -> egui::FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 820.))),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.show(ui));
    output.textures_delta.clear();
    output
}

/// Проверяем фактические заливки широких панелей, а не только выбранный цвет.
fn strips(ctx: &Context, app: &mut App) -> Vec<Color32> {
    frame(ctx, app)
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Rect(r) if r.rect.width() > 600. => Some(r.fill),
            _ => None,
        })
        .collect()
}

#[test]
fn vba_keywords_keep_their_color_when_the_panel_is_tinted() {
    let ctx = Context::default();
    let mut app = window(&ctx);
    app.window.theme = Theme::Light;
    let (name, mut doc) =
        ro_shell::blank(ro_documents::DocumentKind::Writer, &app.options()).unwrap();
    let edit = ro_commands::Edit::SetMacro {
        module: "Module1".into(),
        code: "Sub Example()\nEnd Sub\n".into(),
        lines: None,
        kind: None,
    };
    ro_commands::edit_macros(&mut doc, &edit, None).unwrap();
    app.window.open(name, None, doc);
    app.window.panels.toggle(Panel::Macros);
    for enabled in [false, true] {
        app.shared.settings.editor_tint = enabled;
        let output = frame(&ctx, &mut app);
        let keyword = output.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.job.text.starts_with("Sub Example()") => t
                .galley
                .job
                .sections
                .iter()
                .find(|section| section.byte_range == (ByteIndex(0)..ByteIndex(3)))
                .map(|section| section.format.color),
            _ => None,
        });
        assert_eq!(keyword, Some(Colors::light().kind(KindColor::Writer)));
    }
}

#[test]
fn editor_tint_tracks_tabs_and_keeps_vba_local() {
    let ctx = Context::default();
    let mut app = window(&ctx);
    app.window.theme = Theme::Light;
    app.shared.settings.editor_tint = true;
    let base = Colors::light();
    assert!(strips(&ctx, &mut app).contains(&base.bar));
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic/monthly-report/ru");
    let mut tabs = Vec::new();
    for (name, kind) in [
        ("report.docx", KindColor::Writer),
        ("book.xlsx", KindColor::Sheets),
        ("deck.pptx", KindColor::Slides),
        ("plan.md", KindColor::Markdown),
        ("invoice.pdf", KindColor::Pdf),
    ] {
        let file = ro_shell::load(&folder.join(name), &app.options(), Language::Russian).unwrap();
        tabs.push((app.window.open(name, None, file.document), kind));
    }
    for (ext, kind) in [
        ("tex", KindColor::Latex),
        ("rs", KindColor::Code),
        ("py", KindColor::Code),
        ("txt", KindColor::Plain),
        ("log", KindColor::Plain),
    ] {
        let doc = OpenDocument::open_own(b"example".to_vec(), ext, &app.options()).unwrap();
        tabs.push((app.window.open(format!("file.{ext}"), None, doc), kind));
    }
    for (tab, kind) in tabs {
        app.window.activate(tab);
        let painted = strips(&ctx, &mut app);
        let tinted = base.tinted(kind);
        assert!(painted.contains(&tinted.bar), "{kind:?}: {painted:?}");
        assert!(painted.contains(&tinted.panel));
        assert_eq!(app.shared.kit.colors.bar, base.bar);
        assert_eq!(ctx.global_style().visuals.panel_fill, base.panel);
        assert!(!app.window.active().unwrap().document.is_dirty());
    }
    let writer = app.window.tabs()[0].id();
    app.window.activate(writer);
    app.window.panels.toggle(Panel::Macros);
    let painted = strips(&ctx, &mut app);
    assert!(painted.contains(&base.tinted(KindColor::Writer).bar));
    assert!(painted.contains(&base.tinted(KindColor::Code).panel));
    app.window.theme = Theme::Contrast;
    assert!(strips(&ctx, &mut app).contains(&Colors::contrast().bar));
    app.window.theme = Theme::Dark;
    assert!(strips(&ctx, &mut app).contains(&Colors::dark().tinted(KindColor::Writer).bar));
    app.shared.settings.editor_tint = false;
    let painted = strips(&ctx, &mut app);
    assert!(painted.contains(&Colors::dark().bar));
    assert!(!painted.contains(&Colors::dark().tinted(KindColor::Code).panel));
}

#[test]
fn search_and_spelling_strips_follow_the_active_editor() {
    let ctx = Context::default();
    let mut app = window(&ctx);
    let doc = OpenDocument::open_own(b"print(1)".to_vec(), "py", &app.options()).unwrap();
    app.window.open("file.py", None, doc);
    for (theme, base) in [
        (Theme::Dark, Colors::dark()),
        (Theme::Light, Colors::light()),
        (Theme::Contrast, Colors::contrast()),
    ] {
        app.window.theme = theme;
        for enabled in [false, true] {
            app.shared.settings.editor_tint = enabled;
            let fill = if enabled && theme != Theme::Contrast {
                base.tinted(KindColor::Code).panel
            } else {
                base.raised
            };
            let count = |app: &mut App| {
                strips(&ctx, app)
                    .iter()
                    .filter(|&&color| color == fill)
                    .count()
            };
            let before = count(&mut app);
            app.finder = Some(Default::default());
            assert_eq!(count(&mut app), before + 1);
            app.finder = None;
            app.proofer = Some(Default::default());
            assert_eq!(count(&mut app), before + 1);
            app.proofer = None;
        }
    }
}
