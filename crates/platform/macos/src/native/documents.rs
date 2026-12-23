//! Finder присылает первое событие до создания окна. В обработчике
//! извлекаем только локальные пути. Документы открывает обычная очередь.

use std::cell::{Cell, OnceCell};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSApplicationWillFinishLaunchingNotification};
use objc2_foundation::{
    NSAppleEventDescriptor as Descriptor, NSAppleEventManager as Manager, NSNotification,
    NSNotificationCenter, NSObject, NSObjectProtocol, NSURL,
    NSURLBookmarkResolutionOptions as Options,
};

// Идентификаторы kCoreEventClass, kAEOpenDocuments, keyDirectObject и
// типы файлов из заголовков Apple Events.
const CORE: u32 = u32::from_be_bytes(*b"aevt");
const OPEN: u32 = u32::from_be_bytes(*b"odoc");
const DIRECT: u32 = u32::from_be_bytes(*b"----");
const FILE: u32 = u32::from_be_bytes(*b"furl");
const BOOKMARK: u32 = u32::from_be_bytes(*b"bmrk");

fn file_url(item: &Descriptor) -> Option<Retained<NSURL>> {
    match item.descriptorType() {
        FILE => item.fileURLValue(),
        BOOKMARK => {
            let options = Options::WithoutUI
                | Options::WithoutMounting
                | Options::WithoutImplicitStartAccessing;
            // SAFETY: дескриптор владеет данными на время вызова. Последний
            // параметр допускает null, обновление закладки не запрашиваем.
            unsafe {
                NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
                    &item.data(),
                    options,
                    None,
                    std::ptr::null_mut(),
                )
            }
            .ok()
        }
        _ => None,
    }
}

fn local_path(url: &NSURL) -> Option<PathBuf> {
    if !url.isFileURL()
        || url.host().is_some_and(|host| {
            !host.is_empty() && !host.to_string().eq_ignore_ascii_case("localhost")
        })
    {
        return None;
    }
    url.to_file_path().filter(|path| path.is_absolute())
}

fn paths(event: &Descriptor) -> Vec<PathBuf> {
    let Some(list) = event.paramDescriptorForKeyword(DIRECT) else {
        return Vec::new();
    };
    (1..=list.numberOfItems())
        .filter_map(|index| list.descriptorAtIndex(index))
        // Без автоматического преобразования строк или псевдонимов в URL.
        .filter_map(|item| file_url(&item))
        .filter_map(|url| local_path(&url))
        .collect()
}

struct State {
    send: Sender<Vec<PathBuf>>,
    wake: OnceCell<Box<dyn Fn()>>,
    registered: Cell<bool>,
}

define_class!(
    // SAFETY: обычный подкласс NSObject без переопределения управления
    // памятью. Поля инициализируются на главном потоке до вызова init.
    #[unsafe(super = NSObject)]
    #[name = "RustOfficeFileTarget"]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Target;

    // SAFETY: NSObject уже реализует требования протокола.
    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        // SAFETY: уведомление AppKit доставляется в главном потоке,
        // наблюдатель получает один NSNotification и возвращает void.
        #[unsafe(method(willFinishLaunching:))]
        fn register(&self, _: &NSNotification) {
            // SAFETY: селектор объявлен ниже с сигнатурой из NSAppleEventManager.h.
            // Удерживаем обработчик до снятия регистрации в Drop.
            unsafe {
                Manager::sharedAppleEventManager()
                    .setEventHandler_andSelector_forEventClass_andEventID(
                        self, sel!(openDocuments:withReplyEvent:), CORE, OPEN,
                    );
            }
            self.ivars().registered.set(true);
        }

        // SAFETY: NSAppleEventManager передаёт два живых дескриптора,
        // возвращаем void. Событие и ответ не сохраняем и не изменяем.
        #[unsafe(method(openDocuments:withReplyEvent:))]
        fn open(&self, event: &Descriptor, _: &Descriptor) {
            let state = self.ivars();
            let files = paths(event);
            if !files.is_empty() && state.send.send(files).is_ok()
                && let Some(wake) = state.wake.get()
            {
                wake();
            }
        }
    }
);

/// Один обработчик на приложение. Живёт от запуска до закрытия окна.
pub struct OpenDocuments {
    target: Retained<Target>,
    receive: Receiver<Vec<PathBuf>>,
}

impl OpenDocuments {
    /// Вызывается до запуска цикла событий, только на главном потоке.
    pub fn listen() -> io::Result<Self> {
        let mtm = MainThreadMarker::new().ok_or_else(|| io::Error::other("AppKit main thread"))?;
        let app = NSApplication::sharedApplication(mtm);
        let (send, receive) = mpsc::channel();
        let this = Target::alloc(mtm).set_ivars(State {
            send,
            wake: OnceCell::new(),
            registered: Cell::new(false),
        });
        // SAFETY: выделенный объект получает стандартный init ровно один раз.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        // Сразу после sharedApplication ещё рано регистрировать событие
        // открытия. AppKit заменит обработчик на системный при запуске.
        // SAFETY: стандартное уведомление NSApplication, живой наблюдатель
        // с подходящей сигнатурой. Отписываемся до освобождения объекта.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &target,
                sel!(willFinishLaunching:),
                Some(NSApplicationWillFinishLaunchingNotification),
                Some(&app),
            );
        }
        Ok(Self { target, receive })
    }

    /// Пропущенные до первого кадра события уже ждут в очереди.
    pub fn on_open(&self, wake: impl Fn() + 'static) {
        self.target.ivars().wake.get_or_init(|| Box::new(wake));
    }

    pub fn pending(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.receive.try_iter().flatten()
    }
}

impl Drop for OpenDocuments {
    fn drop(&mut self) {
        // SAFETY: снимаем все уведомления только собственного наблюдателя.
        unsafe {
            NSNotificationCenter::defaultCenter().removeObserver(&self.target);
        }
        if self.target.ivars().registered.get() {
            Manager::sharedAppleEventManager()
                .removeEventHandlerForEventClass_andEventID(CORE, OPEN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSString;

    #[test]
    fn only_local_files_in_order() {
        let event =
            Descriptor::appleEventWithEventClass_eventID_targetDescriptor_returnID_transactionID(
                CORE, OPEN, None, -1, 0,
            );
        assert!(paths(&event).is_empty());
        let list = Descriptor::listDescriptor();
        for path in ["/tmp/Отчёт 1 🙂.md", "/tmp/b.docx"] {
            let url = NSURL::from_file_path(path).unwrap();
            list.insertDescriptor_atIndex(&Descriptor::descriptorWithFileURL(&url), 0);
        }
        let text = Descriptor::descriptorWithString(&NSString::from_str("file:///tmp/unwanted"));
        list.insertDescriptor_atIndex(&text, 0);
        event.setParamDescriptor_forKeyword(&list, DIRECT);
        let files = paths(&event);
        assert_eq!(files.len(), 2);
        // NSURL вправе разложить ё на два знака при получении пути.
        assert!(matches!(
            files[0].to_str(),
            Some("/tmp/Отчёт 1 🙂.md" | "/tmp/Отче\u{308}т 1 🙂.md")
        ));
        assert_eq!(files[1], PathBuf::from("/tmp/b.docx"));
    }

    #[test]
    fn finder_opens_bookmarks() {
        let exe = std::env::current_exe().unwrap();
        let url = NSURL::from_file_path(&exe).unwrap();
        let data = url
            .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
                objc2_foundation::NSURLBookmarkCreationOptions::WithoutImplicitSecurityScope,
                None,
                None,
            )
            .unwrap();
        let item = Descriptor::descriptorWithDescriptorType_data(
            u32::from_be_bytes(*b"bmrk"),
            Some(&data),
        )
        .unwrap();
        let event =
            Descriptor::appleEventWithEventClass_eventID_targetDescriptor_returnID_transactionID(
                CORE, OPEN, None, -1, 0,
            );
        let list = Descriptor::listDescriptor();
        list.insertDescriptor_atIndex(&item, 0);
        event.setParamDescriptor_forKeyword(&list, DIRECT);
        let files = paths(&event);
        assert_eq!(files.len(), 1);
        assert_eq!(
            files[0].canonicalize().unwrap(),
            exe.canonicalize().unwrap()
        );
    }

    #[test]
    fn links_cannot_trigger_network_access() {
        for url in [
            "https://example.invalid/a.md",
            "file://example.invalid/a.md",
        ] {
            let url = NSURL::URLWithString(&NSString::from_str(url)).unwrap();
            assert!(local_path(&url).is_none());
        }
    }
}
