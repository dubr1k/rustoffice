//! Названия, команды и сочетания приходят из ro-shell. Системное меню
//! приложения принадлежит winit. Выход из него проходит проверку черновиков.

use std::io;

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags as Flags, NSMenu, NSMenuItem};
use objc2_foundation::NSString;
use ro_i18n::{Language, Phrase};
use ro_shell::{Action, Command, Keys, Window, catalog};

use super::delegate::Delegate;

const GROUPS: [Phrase; 6] = [
    Phrase::new("Файл", "File"),
    Phrase::new("Правка", "Edit"),
    Phrase::new("Формат", "Format"),
    Phrase::new("Документ", "Document"),
    Phrase::new("Вид", "View"),
    Phrase::new("Окно", "Window"),
];

fn group(command: &Command) -> usize {
    match command {
        Command::New(_)
        | Command::Open
        | Command::Save
        | Command::SaveAs
        | Command::SaveAsTemplate
        | Command::Export(_)
        | Command::Print
        | Command::Properties
        | Command::Versions
        | Command::Coedit
        | Command::JoinCoediting
        | Command::Password
        | Command::Close
        | Command::CloseWindow => 0,
        Command::Edit(Action::Undo | Action::Redo | Action::Delete | Action::SelectAll)
        | Command::Cut
        | Command::Copy
        | Command::Paste
        | Command::PastePlain
        | Command::Find
        | Command::FollowName
        | Command::ShowPages
        | Command::Spelling => 1,
        Command::Edit(
            Action::Bold
            | Action::Italic
            | Action::Underline
            | Action::Strike
            | Action::Style(_)
            | Action::Align(_)
            | Action::List(_)
            | Action::Heading(_)
            | Action::Background(_),
        ) => 2,
        Command::Edit(_)
        | Command::WordCount
        | Command::RenameSheet
        | Command::RenameSection
        | Command::EditMaster
        | Command::Pen
        | Command::EditPage
        | Command::Redact
        | Command::Recognize
        | Command::RecognizeAll
        | Command::InsertPages
        | Command::ExtractPages
        | Command::SplitPages
        | Command::StartShow
        | Command::StartShowHere
        | Command::StartPresenter
        | Command::Rehearse
        | Command::RecordShow
        | Command::SetUpShow
        | Command::InsertImage
        | Command::ReplaceImage
        | Command::EditLink
        | Command::InsertEquation
        | Command::AddComment
        | Command::NewStyle
        | Command::EditNote(_)
        | Command::InsertRecording => 3,
        Command::NewWindow | Command::MoveTab | Command::NextTab | Command::PreviousTab => 5,
        _ => 4,
    }
}

fn equivalent(keys: Keys) -> (String, Flags) {
    let mut mask = Flags::empty();
    if keys.primary {
        // Cmd+Tab принадлежит переключателю приложений macOS.
        mask |= if keys.key == "Tab" {
            Flags::Control
        } else {
            Flags::Command
        };
    }
    if keys.shift {
        mask |= Flags::Shift;
    }
    if keys.alt {
        mask |= Flags::Option;
    }
    let key = match keys.key {
        "Tab" => "\t".into(),
        "Enter" => "\r".into(),
        "F5" => "\u{f708}".into(),
        "F7" => "\u{f70a}".into(),
        "F9" => "\u{f70c}".into(),
        "F11" => "\u{f70e}".into(),
        "F12" => "\u{f70f}".into(),
        "PageUp" => "\u{f72c}".into(),
        "PageDown" => "\u{f72d}".into(),
        // AppKit сопоставляет символ с учётом Shift в charactersIgnoringModifiers.
        name if keys.shift => name.to_ascii_uppercase(),
        name => name.to_ascii_lowercase(),
    };
    (key, mask)
}

struct Group {
    title: Retained<NSMenuItem>,
    menu: Retained<NSMenu>,
}

struct Item {
    view: Retained<NSMenuItem>,
    previous: Option<(bool, bool)>,
}

pub(super) struct Menus {
    application: Retained<NSMenu>,
    groups: [Group; GROUPS.len()],
    items: Vec<Item>,
}

// winit подставляет имя процесса и английские подписи. Опознаём команды
// по действиям AppKit, а «Службы» — по зарегистрированному подменю.
// Не меняем адресатов, сочетания и названия служб сторонних приложений.
fn application_title(action: Option<Sel>, services: bool) -> Option<Phrase> {
    if services {
        Some(Phrase::new("Службы", "Services"))
    } else if action == Some(sel!(orderFrontStandardAboutPanel:)) {
        Some(Phrase::new("О программе RustOffice", "About RustOffice"))
    } else if action == Some(sel!(hide:)) {
        Some(Phrase::new("Скрыть RustOffice", "Hide RustOffice"))
    } else if action == Some(sel!(hideOtherApplications:)) {
        Some(Phrase::new("Скрыть остальные", "Hide Others"))
    } else if action == Some(sel!(unhideAllApplications:)) {
        Some(Phrase::new("Показать все", "Show All"))
    } else {
        None
    }
}

fn label_application(menu: &NSMenu, language: Language) {
    let services = NSApplication::sharedApplication(menu.mtm()).servicesMenu();
    let items = menu.itemArray();
    for index in 0..items.count() {
        let item = items.objectAtIndex(index);
        let submenu = item.submenu();
        let is_services = services
            .as_deref()
            .zip(submenu.as_deref())
            .is_some_and(|(a, b)| std::ptr::eq(a, b));
        if let Some(title) = application_title(item.action(), is_services) {
            let name = NSString::from_str(title.get(language));
            item.setTitle(&name);
            if is_services && let Some(submenu) = submenu {
                submenu.setTitle(&name);
            }
        }
    }
}

fn quit_item(application: &NSMenu) -> Option<Retained<NSMenuItem>> {
    let items = application.itemArray();
    (0..items.count())
        .map(|i| items.objectAtIndex(i))
        .find(|item| item.action() == Some(sel!(terminate:)))
}

impl Menus {
    pub fn install(root: &NSMenu, target: &Delegate) -> io::Result<Self> {
        let mtm = target.mtm();
        let application = root
            .itemArray()
            .firstObject()
            .and_then(|item| item.submenu())
            .ok_or_else(|| io::Error::other("NSMenu application"))?;
        let quit = quit_item(&application).ok_or_else(|| io::Error::other("NSMenu terminate:"))?;
        let groups = GROUPS.map(|_| {
            let menu = NSMenu::new(mtm);
            menu.setAutoenablesItems(false);
            let title = NSMenuItem::new(mtm);
            root.addItem(&title);
            title.setSubmenu(Some(&menu));
            Group { title, menu }
        });
        let mut items = Vec::new();
        for (index, entry) in catalog().iter().enumerate() {
            let view = if entry.command == Command::Quit {
                quit.clone()
            } else if matches!(entry.command, Command::ReviewSettings | Command::Updates) {
                let item = NSMenuItem::new(mtm);
                application.insertItem_atIndex(&item, 1);
                item
            } else {
                let item = NSMenuItem::new(mtm);
                let menu = &groups[group(&entry.command)].menu;
                if matches!(
                    entry.command,
                    Command::Open
                        | Command::Cut
                        | Command::Find
                        | Command::ZoomIn
                        | Command::Language(Language::Russian)
                        | Command::Interface(ro_shell::Interface::Compact)
                        | Command::Theme(ro_shell::Theme::System)
                ) {
                    menu.addItem(&NSMenuItem::separatorItem(mtm));
                }
                menu.addItem(&item);
                item
            };
            view.setTag((index + 1) as isize);
            if let Some(keys) = entry.keys {
                let (key, mask) = equivalent(keys);
                view.setKeyEquivalent(&NSString::from_str(&key));
                view.setKeyEquivalentModifierMask(mask);
            }
            // SAFETY: один аргумент id, void. Время жизни объекта-адресата
            // покрывает все меню. AppKit обнуляет слабую ссылку при удалении.
            unsafe {
                view.setTarget(Some(target));
                view.setAction(Some(sel!(rustOfficeCommand:)));
            }
            items.push(Item {
                view,
                previous: None,
            });
        }
        Ok(Self {
            application,
            groups,
            items,
        })
    }

    pub fn sync(
        &mut self,
        state: &Window,
        relabel: bool,
        enabled: &impl Fn(&Command) -> bool,
    ) -> bool {
        let relabel = relabel
            || self
                .items
                .first()
                .is_some_and(|item| item.previous.is_none());
        if relabel {
            label_application(&self.application, state.language);
            for (group, title) in self.groups.iter().zip(GROUPS) {
                let name = NSString::from_str(title.get(state.language));
                group.title.setTitle(&name);
                group.menu.setTitle(&name);
            }
        }
        let mut changed = false;
        for (item, entry) in self.items.iter_mut().zip(catalog()) {
            if relabel {
                let name = entry.title.get(state.language);
                let title = if entry.command == Command::Quit {
                    state
                        .language
                        .pick("Завершить RustOffice", "Quit RustOffice")
                } else {
                    name
                };
                item.view.setTitle(&NSString::from_str(title));
            }
            let checked = match entry.command {
                Command::Toggle(panel) => state.panels.shows(panel),
                Command::Focus => state.panels.focus,
                Command::ReviewTools => state.panels.review,
                Command::Discussion => state.panels.discussion,
                Command::Interface(mode) => state.interface == mode,
                Command::FormattingMarks => state.formatting_marks,
                Command::MarkMistakes => state.marks_mistakes,
                Command::ShareWithAgents => state.is_shared,
                Command::RecordMacro => state.is_recording,
                Command::Language(language) => language == state.language,
                Command::Theme(theme) => theme == state.theme,
                Command::EditorTint => state.editor_tint,
                _ => false,
            };
            let available = enabled(&entry.command);
            if item.previous.is_none_or(|(was, _)| was != available) {
                item.view.setEnabled(available);
                changed = true;
            }
            if item.previous.is_none_or(|(_, was)| was != checked) {
                item.view.setState(isize::from(checked));
            }
            item.previous = Some((available, checked));
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn application_commands_follow_the_language_without_using_the_process_name() {
        for (action, services, ru, en) in [
            (
                Some(sel!(orderFrontStandardAboutPanel:)),
                false,
                "О программе RustOffice",
                "About RustOffice",
            ),
            (None, true, "Службы", "Services"),
            (
                Some(sel!(hide:)),
                false,
                "Скрыть RustOffice",
                "Hide RustOffice",
            ),
            (
                Some(sel!(hideOtherApplications:)),
                false,
                "Скрыть остальные",
                "Hide Others",
            ),
            (
                Some(sel!(unhideAllApplications:)),
                false,
                "Показать все",
                "Show All",
            ),
        ] {
            let title = application_title(action, services).unwrap();
            assert_eq!(title.get(Language::Russian), ru);
            assert_eq!(title.get(Language::English), en);
        }
        assert!(application_title(None, false).is_none());
        assert!(application_title(Some(sel!(copy:)), false).is_none());
    }

    #[test]
    fn distinct_shortcuts_stay_distinct_and_leave_cmd_tab_to_the_system() {
        let mut seen = std::collections::HashMap::new();
        for keys in catalog().iter().filter_map(|entry| entry.keys) {
            let pair = equivalent(keys);
            assert_eq!(pair.0.chars().count(), 1);
            if keys.shift && keys.key.len() == 1 {
                assert_eq!(pair.0, keys.key.to_ascii_uppercase());
            }
            if pair.0 == "\t" {
                assert!(pair.1.contains(Flags::Control));
                assert!(!pair.1.contains(Flags::Command));
            }
            // Одни и те же клавиши (например, F9) могут служить разным редакторам.
            // Доступность проверяет ro-shell, здесь проверяем преобразование в AppKit.
            if let Some(previous) = seen.insert((pair.0, pair.1.bits()), keys) {
                assert_eq!(previous, keys);
            }
        }
    }
}
