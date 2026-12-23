//! Возврат свободных страниц macOS после закрытия последнего документа.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

unsafe extern "C" {
    fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
}

static RUNNING: AtomicBool = AtomicBool::new(false);

/// Проверка всех зон аллокатора может занять время. Не задерживаем AppKit
/// и не запускаем несколько обходов при закрытии группы окон.
pub fn release_unused_memory() {
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    let started = thread::Builder::new().spawn(|| {
        // SAFETY: согласно malloc/malloc.h, NULL обозначает все зоны,
        // нулевая цель разрешает вернуть все свободные страницы. Адреса
        // объектов не передаются, живыми выделениями управляет сам malloc.
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
        RUNNING.store(false, Ordering::Relaxed);
    });
    if started.is_err() {
        RUNNING.store(false, Ordering::Relaxed);
    }
}
