use super::*;
use crate::catalog;
use ro_i18n::Language;

#[test]
fn every_command_has_a_home_and_shortcuts_are_unique() {
    let layout = layout();
    assert_eq!(layout.bar.len(), 6);
    let mut counts = vec![0; catalog().len()];
    for menu in layout.bar.iter().chain([&layout.settings]) {
        let mut previous_divider = true;
        let mut rows = 0;
        for section in &menu.sections {
            let Section::Commands { title, indices, .. } = section else {
                assert!(!previous_divider);
                previous_divider = true;
                continue;
            };
            previous_divider = false;
            assert!(!indices.is_empty(), "{title:?}");
            if let Some(title) = title {
                for lang in Language::ALL {
                    assert!(!title.get(lang).is_empty());
                }
                rows += 1;
                if matches!(
                    section,
                    Section::Commands {
                        visibility: Visibility::Always,
                        ..
                    }
                ) {
                    assert!(indices.len() <= 16, "{title:?}");
                }
            } else {
                rows += indices.len();
            }
            for &i in indices {
                counts[i] += 1;
            }
        }
        assert!(!previous_divider);
        assert!(
            rows <= 16
                || menu.sections.iter().all(|s| matches!(
                    s,
                    Section::Commands {
                        visibility: Visibility::Context,
                        ..
                    }
                )),
            "{:?}",
            menu.title
        );
    }
    for (count, entry) in counts.into_iter().zip(catalog()) {
        match entry.command {
            // У этих команд своё постоянное место в меню приложения и в «⋯».
            Command::Quit | Command::Updates => assert_eq!(count, 0),
            Command::Theme(_)
            | Command::EditorTint
            | Command::Language(_)
            | Command::Interface(_)
            | Command::MarkMistakes => {
                assert_eq!(count, 2);
                assert!(entry.keys.is_none());
            }
            _ => assert_eq!(count, 1, "{:?}", entry.command),
        }
    }
}

#[test]
fn tint_follows_themes_in_both_places() {
    let mut expected = crate::Theme::ALL.map(Command::Theme).to_vec();
    expected.push(Command::EditorTint);
    for menu in [&layout().settings, &layout().bar[4]] {
        let Section::Commands {
            title: Some(title),
            indices,
            ..
        } = &menu.sections[0]
        else {
            panic!("theme submenu missing");
        };
        assert_eq!(title.get(Language::Russian), "Тема");
        assert_eq!(title.get(Language::English), "Theme");
        assert!(indices.iter().map(|&i| &catalog()[i].command).eq(&expected));
    }
}

#[test]
fn document_sections_follow_the_active_editor() {
    use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
    let spec = &layout().bar[3];
    for (kind, wanted) in [
        (DocumentKind::Writer, "Поля"),
        (DocumentKind::Sheets, "Сортировка и фильтры"),
        (DocumentKind::Slides, "Показ слайдов"),
        (DocumentKind::Markdown, "Задачи"),
        (DocumentKind::Latex, "LaTeX"),
        (DocumentKind::Pdf, "Страницы PDF"),
    ] {
        let options = OpenOptions::default();
        let doc = match kind {
            DocumentKind::Pdf => {
                let bytes = include_bytes!("../../../../fixtures/synthetic/F01.pdf");
                OpenDocument::open(bytes.as_slice(), &options).unwrap()
            }
            _ => OpenDocument::blank(kind, &options).unwrap(),
        };
        let mut shown = vec![];
        for section in &spec.sections {
            let Section::Commands {
                title: Some(title),
                indices,
                visibility: Visibility::Context,
            } = section
            else {
                panic!("expected a contextual document submenu");
            };
            // В одном разделе есть команды разных редакторов. Считаем
            // строки, доступные одновременно для конкретного документа.
            let visible = indices
                .iter()
                .filter(|&&i| catalog()[i].command.is_available(Some(&doc)))
                .count();
            assert!(visible <= 16, "{kind:?}: {title:?} ({visible})");
            if visible > 0 {
                shown.push(title.get(Language::Russian));
            }
        }
        assert!(
            shown.contains(&wanted) && shown.len() <= 12,
            "{kind:?}: {shown:?}"
        );
        assert_eq!(
            shown.contains(&"Показ слайдов"),
            kind == DocumentKind::Slides
        );
        assert_eq!(shown.contains(&"Листы"), kind == DocumentKind::Sheets);
    }
}
