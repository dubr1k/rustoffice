//! Системный лист печати для уже подготовленного PDF. Никаких временных файлов.
use objc2::{
    MainThreadMarker, class, msg_send,
    rc::{Allocated, Retained},
    runtime::AnyObject,
};
use objc2_app_kit::{NSApplication, NSPrintInfo, NSPrintOperation};
use objc2_foundation::{NSData, NSString};

#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {}

/// Возвращает управление сразу после открытия листа, без вложенного цикла событий.
pub fn show_print_panel(bytes: &[u8], title: &str) -> Option<()> {
    let mtm = MainThreadMarker::new()?;
    let window = NSApplication::sharedApplication(mtm).keyWindow()?;
    if window.attachedSheet().is_some() {
        return None;
    }
    let data = NSData::with_bytes(bytes);
    // SAFETY: PDFKit подключён системным фреймворком. initWithData: принимает
    // NSData и возвращает PDFDocument или nil. Сигнатура PDFDocument.h для
    // печати — NSPrintInfo*, NSInteger (DownToFit = 2), BOOL.
    let operation = unsafe {
        let alloc: Allocated<AnyObject> = msg_send![class!(PDFDocument), alloc];
        let doc: Option<Retained<AnyObject>> = msg_send![alloc, initWithData: &*data];
        let doc = doc?;
        let info = NSPrintInfo::new();
        let op: Option<Retained<NSPrintOperation>> = msg_send![&*doc, printOperationForPrintInfo: &*info, scalingMode: 2isize, autoRotate: true];
        op?
    };
    operation.setJobTitle(Some(&NSString::from_str(title)));
    operation.setShowsPrintPanel(true);
    // SAFETY: AppKit владеет операцией до завершения листа. Главный поток,
    // живое окно, нет ни делегата, ни селектора, ни данных обратного вызова.
    unsafe {
        operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
            &window,
            None,
            None,
            std::ptr::null_mut(),
        )
    };
    Some(())
}
