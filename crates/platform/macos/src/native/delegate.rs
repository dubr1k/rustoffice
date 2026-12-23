//! Один адресат для меню и кнопок. tag равен индексу в каталоге плюс один.
//! Нулевой tag AppKit оставляем разделителям и системным пунктам.

use std::cell::Cell;
use std::sync::mpsc::Sender;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSMenuItem, NSToolbar, NSToolbarDelegate, NSToolbarItem};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};
use ro_i18n::Language;
use ro_shell::{Command, Entry, catalog};

use super::toolbar;

pub(super) fn entry(tag: isize) -> Option<&'static Entry> {
    catalog().get(usize::try_from(tag).ok()?.checked_sub(1)?)
}

pub(super) struct State {
    language: Cell<Language>,
    send: Sender<Command>,
    wake: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject разрешает наследование, нет собственной реализации
    // Drop. Инициализируем все поля перед вызовом init на главном потоке.
    #[unsafe(super = NSObject)]
    #[name = "RustOfficeCommandTarget"]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    pub(super) struct Delegate;

    // SAFETY: требования NSObjectProtocol выполнены суперклассом.
    unsafe impl NSObjectProtocol for Delegate {}

    impl Delegate {
        // SAFETY: действие AppKit принимает один id и возвращает void.
        // Тип отправителя проверяем до чтения свойства tag.
        #[unsafe(method(rustOfficeCommand:))]
        fn invoke(&self, sender: Option<&AnyObject>) {
            let Some(sender) = sender else { return };
            let tag = if let Some(item) = sender.downcast_ref::<NSMenuItem>() {
                item.tag()
            } else if let Some(item) = sender.downcast_ref::<NSToolbarItem>() {
                item.tag()
            } else {
                return;
            };
            let state = self.ivars();
            if let Some(item) = entry(tag)
                && state.send.send(item.command.clone()).is_ok()
            {
                (state.wake)();
            }
        }
    }

    // SAFETY: точные сигнатуры NSToolbarDelegate из objc2-app-kit. Все
    // возвращаемые объекты созданы на главном потоке и передаются через
    // method_id по правилам управления памятью Objective-C.
    unsafe impl NSToolbarDelegate for Delegate {
        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn defaults(&self, _: &NSToolbar) -> Retained<NSArray<NSString>> {
            toolbar::identifiers()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed(&self, _: &NSToolbar) -> Retained<NSArray<NSString>> {
            toolbar::identifiers()
        }

        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item(&self, _: &NSToolbar, id: &NSString, _: bool) -> Option<Retained<NSToolbarItem>> {
            toolbar::make(self, id, self.ivars().language.get())
        }
    }
);

impl Delegate {
    pub fn new(
        mtm: MainThreadMarker,
        language: Language,
        send: Sender<Command>,
        wake: impl Fn() + 'static,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State {
            language: Cell::new(language),
            send,
            wake: Box::new(wake),
        });
        // SAFETY: стандартный init NSObject, получатель выделен ровно один раз.
        unsafe { msg_send![super(this), init] }
    }

    pub fn set_language(&self, language: Language) {
        self.ivars().language.set(language);
    }
}
