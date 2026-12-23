//! Стандартные группы AppKit. Материал панели и контраст символов выбирает ОС.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSImage, NSToolbar, NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem,
    NSWindow, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSString};
use ro_i18n::Language;
use ro_shell::{Action, Command, Entry, Panel, catalog};

use super::delegate::{Delegate, entry};

struct Tool(&'static str, &'static str, Command);

const TOOLS: [Tool; 6] = [
    Tool("open", "folder", Command::Open),
    Tool("save", "square.and.arrow.down", Command::Save),
    Tool("undo", "arrow.uturn.backward", Command::Edit(Action::Undo)),
    Tool("redo", "arrow.uturn.forward", Command::Edit(Action::Redo)),
    Tool("assistant", "sparkles", Command::Toggle(Panel::Assistant)),
    Tool(
        "inspector",
        "sidebar.right",
        Command::Toggle(Panel::Inspector),
    ),
];

pub(super) fn install(window: &NSWindow, target: &Delegate) -> Retained<NSToolbar> {
    let name = NSString::from_str("RustOffice.Main");
    let bar = NSToolbar::initWithIdentifier(NSToolbar::alloc(target.mtm()), &name);
    bar.setDelegate(Some(ProtocolObject::from_ref(target)));
    bar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
    bar.setAllowsUserCustomization(false);
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    window.setToolbar(Some(&bar));
    bar.setVisible(true);
    bar
}

pub(super) fn identifiers() -> Retained<NSArray<NSString>> {
    let ids = TOOLS.map(|tool| NSString::from_str(tool.0));
    // SAFETY: константа AppKit существует во всех целевых версиях macOS.
    let space = unsafe { NSToolbarFlexibleSpaceItemIdentifier };
    NSArray::from_slice(&[&ids[0], &ids[1], &ids[2], &ids[3], space, &ids[4], &ids[5]])
}

pub(super) fn make(
    target: &Delegate,
    id: &NSString,
    language: Language,
) -> Option<Retained<NSToolbarItem>> {
    let name = id.to_string();
    let tool = TOOLS.iter().find(|tool| tool.0 == name)?;
    let index = catalog().iter().position(|item| item.command == tool.2)?;
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(target.mtm()), id);
    item.setTag((index + 1) as isize);
    item.setAutovalidates(false);
    // SAFETY: действие объявлено в Delegate с сигнатурой void(id).
    // Слабую ссылку AppKit поддерживает сильная ссылка в Controls.
    unsafe {
        item.setTarget(Some(target));
        item.setAction(Some(sel!(rustOfficeCommand:)));
    }
    label(&item, &catalog()[index], tool, language);
    Some(item)
}

fn label(item: &NSToolbarItem, entry: &Entry, tool: &Tool, language: Language) {
    let title = entry.title.get(language);
    let name = NSString::from_str(title);
    let hint = match entry.keys {
        Some(keys) => format!("{title} ({})", keys.label(true)),
        None => title.to_owned(),
    };
    item.setLabel(&name);
    item.setPaletteLabel(&name);
    item.setToolTip(Some(&NSString::from_str(&hint)));
    let symbol = NSString::from_str(tool.1);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&symbol, Some(&name));
    item.setImage(image.as_deref());
}

pub(super) fn sync(
    bar: &NSToolbar,
    language: Language,
    relabel: bool,
    enabled: &impl Fn(&Command) -> bool,
) {
    let items = bar.items();
    for index in 0..items.count() {
        let item = items.objectAtIndex(index);
        let Some(entry) = entry(item.tag()) else {
            continue;
        };
        let available = enabled(&entry.command);
        if available != item.isEnabled() {
            item.setEnabled(available);
        }
        if relabel && let Some(tool) = TOOLS.iter().find(|tool| tool.2 == entry.command) {
            label(&item, entry, tool, language);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_tools_have_translated_commands() {
        for Tool(_, _, command) in TOOLS {
            let item = catalog()
                .iter()
                .find(|entry| entry.command == command)
                .unwrap();
            assert!(!item.title.russian.is_empty() && !item.title.english.is_empty());
        }
    }
}
