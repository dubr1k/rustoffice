//! Названия, команды и сочетания приходят из ro-shell. Системное меню
//! приложения принадлежит winit. Выход из него проходит проверку черновиков.

use std::io;

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags as Flags, NSMenu, NSMenuItem};
use objc2_foundation::NSString;
use ro_i18n::{Language, Phrase};
use ro_shell::{
    Command, Keys, Window, catalog,
    menu::{self, Menu, Section, Visibility},
};

use super::delegate::Delegate;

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
    label: Phrase,
    range: std::ops::Range<usize>,
    contextual: bool,
    title: Retained<NSMenuItem>,
    menu: Retained<NSMenu>,
}

struct Item {
    index: usize,
    hide_disabled: bool,
    view: Retained<NSMenuItem>,
    previous: Option<(bool, bool)>,
}

pub(super) struct Menus {
    application: Retained<NSMenu>,
    groups: Vec<Group>,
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
        let mut menus = Self {
            application,
            groups: Vec::new(),
            items: Vec::new(),
        };
        let layout = menu::layout();
        for group in &layout.bar {
            let item = NSMenuItem::new(mtm);
            root.addItem(&item);
            menus.populate(item, group, target);
        }
        let settings = NSMenuItem::new(mtm);
        menus.application.insertItem_atIndex(&settings, 1);
        menus.populate(settings, &layout.settings, target);
        for (index, entry) in catalog().iter().enumerate() {
            match entry.command {
                Command::Quit => menus.bind(quit.clone(), index, false, target),
                Command::Updates => {
                    let updates = NSMenuItem::new(mtm);
                    menus.application.insertItem_atIndex(&updates, 2);
                    menus.bind(updates, index, false, target);
                }
                _ => {}
            }
        }
        Ok(menus)
    }

    fn populate(&mut self, title: Retained<NSMenuItem>, spec: &Menu, target: &Delegate) {
        let mtm = target.mtm();
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        title.setSubmenu(Some(&menu));
        let first = self.items.len();
        for section in &spec.sections {
            let Section::Commands {
                title: label,
                indices,
                visibility,
            } = section
            else {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                continue;
            };
            let start = self.items.len();
            let parent = if let Some(label) = label {
                let item = NSMenuItem::new(mtm);
                let child = NSMenu::new(mtm);
                child.setAutoenablesItems(false);
                menu.addItem(&item);
                item.setSubmenu(Some(&child));
                self.groups.push(Group {
                    label: *label,
                    title: item,
                    menu: child.clone(),
                    range: start..start + indices.len(),
                    contextual: *visibility == Visibility::Context,
                });
                child
            } else {
                menu.clone()
            };
            for &index in indices {
                if catalog()[index].command == Command::EditorTint {
                    parent.addItem(&NSMenuItem::separatorItem(mtm));
                }
                let view = NSMenuItem::new(mtm);
                parent.addItem(&view);
                self.bind(view, index, *visibility != Visibility::Always, target);
            }
        }
        self.groups.push(Group {
            label: spec.title,
            title,
            menu,
            range: first..self.items.len(),
            contextual: false,
        });
    }

    fn bind(
        &mut self,
        view: Retained<NSMenuItem>,
        index: usize,
        hide_disabled: bool,
        target: &Delegate,
    ) {
        let entry = &catalog()[index];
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
        self.items.push(Item {
            index,
            view,
            hide_disabled,
            previous: None,
        });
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
            for group in &self.groups {
                let name = NSString::from_str(group.label.get(state.language));
                group.title.setTitle(&name);
                group.menu.setTitle(&name);
            }
        }
        let mut changed = false;
        for item in &mut self.items {
            let entry = &catalog()[item.index];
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
                if entry.command == Command::EditorTint {
                    let hint = NSString::from_str(menu::TINT_HINT.get(state.language));
                    item.view.setToolTip(Some(&hint));
                }
            }
            let checked = menu::checked(&entry.command, state);
            let available = enabled(&entry.command);
            if item.previous.is_none_or(|(was, _)| was != available) {
                item.view.setEnabled(available);
                if item.hide_disabled {
                    item.view.setHidden(!available);
                }
                changed = true;
            }
            if item.previous.is_none_or(|(_, was)| was != checked) {
                item.view.setState(isize::from(checked));
            }
            item.previous = Some((available, checked));
        }
        if changed {
            // Отмечаем родительские пункты только при смене доступности.
            // Скрытый раздел не меняет теги команд или их сочетания.
            for group in &self.groups {
                let active = self.items[group.range.clone()]
                    .iter()
                    .any(|i| i.previous.is_some_and(|(on, _)| on));
                group.title.setEnabled(active);
                if group.contextual {
                    group.title.setHidden(!active);
                }
            }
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
