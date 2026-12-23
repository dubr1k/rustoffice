//! Рисунки из файлов рядом с документом. Чтение и распаковка идут в отдельных
//! потоках, вид в это время показывает прежнее состояние.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{ColorImage, Context, Event, TextureHandle, TextureOptions, Vec2};

use crate::picture::{SOON, Turn, decode};

/// Столько файлов читается одновременно.
const AT_ONCE: usize = 3;
/// Больше точек по стороне в окне предпросмотра не различить.
const SIDE: u32 = 2048;
/// Сколько байт занимают рисунки, прежде чем давно не нужные удаляются.
const BUDGET: usize = 192 << 20;

#[derive(Clone)]
pub enum LocalPicture {
    /// Размер известен, если рисунок уже показывали.
    Loading(Option<Vec2>),
    /// Рисунок и его размер в точках файла.
    Ready(TextureHandle, Vec2),
    /// Файла нет, он недоступен или его формат не поддерживается.
    Missing,
}

struct Entry {
    shown: LocalPicture,
    loading: Option<Receiver<Option<ColorImage>>>,
    /// Файл надо прочитать: впервые или заново.
    is_stale: bool,
    used: u64,
}

/// Рисунки одного документа по адресу в нём.
#[derive(Default)]
pub struct LocalPictures {
    entries: HashMap<String, Entry>,
    turn: u64,
}

impl LocalPictures {
    /// Вызывается один раз за кадр до рисования.
    pub fn begin(&mut self, ctx: &Context) {
        self.turn += 1;
        // Пока окно было в стороне, рисунок могли поправить другой программой.
        let is_back = |event: &Event| matches!(event, Event::WindowFocused(true));
        let is_back = ctx.input(|input| input.events.iter().any(is_back));
        for (name, entry) in &mut self.entries {
            entry.is_stale |= is_back;
            entry.receive(ctx, name);
        }
        self.shrink();
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn get(
        &mut self,
        ctx: &Context,
        name: &str,
        read: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
    ) -> LocalPicture {
        let loading = self
            .entries
            .values()
            .filter(|entry| entry.loading.is_some());
        let is_free = loading.count() < AT_ONCE;
        let entry = self.entries.entry(name.to_owned()).or_insert(Entry {
            shown: LocalPicture::Loading(None),
            loading: None,
            is_stale: true,
            used: 0,
        });
        entry.used = self.turn;
        if matches!(entry.shown, LocalPicture::Loading(_)) {
            ctx.request_repaint_after(SOON);
        }
        // Остальным место освободит готовый рисунок: он вызывает новый кадр.
        if entry.is_stale && entry.loading.is_none() && is_free {
            entry.is_stale = false;
            entry.loading = start(ctx, read);
            if entry.loading.is_none() {
                entry.shown = LocalPicture::Missing;
            }
        }
        entry.shown.clone()
    }

    /// Удаляет рисунки, которых давно нет на экране. Их размер остаётся, чтобы
    /// текст не прыгал при возвращении.
    fn shrink(&mut self) {
        let mut total: usize = self.entries.values().map(Entry::bytes).sum();
        if total <= BUDGET {
            return;
        }
        let last = self.turn.saturating_sub(1);
        let mut old: Vec<&mut Entry> = self.entries.values_mut().collect();
        old.retain(|entry| entry.used < last);
        old.sort_by_key(|entry| entry.used);
        for entry in old {
            if total <= BUDGET {
                break;
            }
            total -= entry.bytes();
            if let LocalPicture::Ready(_, size) = &entry.shown {
                entry.shown = LocalPicture::Loading(Some(*size));
                entry.is_stale = true;
            }
        }
    }
}

impl Entry {
    fn bytes(&self) -> usize {
        match &self.shown {
            LocalPicture::Ready(texture, _) => texture.byte_size(),
            _ => 0,
        }
    }

    fn receive(&mut self, ctx: &Context, name: &str) {
        let Some(receiver) = &self.loading else {
            return;
        };
        let image = match receiver.try_recv() {
            Ok(image) => image,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return,
        };
        self.loading = None;
        self.shown = match image {
            Some(image) => {
                let size = image.source_size();
                let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
                LocalPicture::Ready(texture, size)
            }
            None => LocalPicture::Missing,
        };
    }
}

fn start(
    ctx: &Context,
    read: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
) -> Option<Receiver<Option<ColorImage>>> {
    let (sender, receiver) = channel();
    let side = ctx.input(|input| input.max_texture_side) as u32;
    let ctx = ctx.clone();
    let work = move || {
        let decode = |bytes: Vec<u8>| {
            let image = std::panic::catch_unwind(|| decode(&bytes, side.min(SIDE), Turn::Upright));
            image.ok().flatten()
        };
        if sender.send(read().and_then(decode)).is_ok() {
            ctx.request_repaint_after(Duration::ZERO);
        }
    };
    let thread = std::thread::Builder::new().name("local picture".to_owned());
    thread.spawn(work).ok().map(|_| receiver)
}
