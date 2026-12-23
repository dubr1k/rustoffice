//! Звук и видео внутри слайда во время показа.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use ro_i18n::{Language, Localize, tr};
use ro_media::{MediaError, Player, State};
use ro_slides::{Playback, Presentation, ShapeId, SlideId};
use ro_slides_view::{Act, Film, Films, Still};

use crate::recording::{Extracted, stored};

/// Обычная громкость записи PowerPoint. Она соответствует полной громкости
/// системы.
const LOUD: f32 = 80_000.0;
/// Сразу после запуска система ещё сообщает прежнее состояние.
const START: Duration = Duration::from_millis(300);

/// Части файла по имени.
type Parts<'f, 'a> = &'f dyn Fn(&str) -> Option<&'a [u8]>;

/// Запись, вынутая из презентации.
#[derive(Clone)]
struct Taken {
    path: PathBuf,
    is_video: bool,
    size: Option<(u32, u32)>,
}

/// Запись на слайде.
type Place = (SlideId, ShapeId);

/// Почему запись не запустилась.
pub(crate) enum Trouble {
    Content(String),
    Media(MediaError),
    Folder(std::io::Error),
}

impl Trouble {
    pub fn localize(&self, language: Language) -> String {
        match self {
            Self::Content(reason) => reason.clone(),
            Self::Media(error) => error.localize(language),
            Self::Folder(error) => tr!(
                language,
                "запись не вынута из презентации: {error}",
                "the recording was not extracted from the deck: {error}"
            ),
        }
    }
}

struct Playing {
    place: Place,
    player: Player,
    texture: Option<TextureHandle>,
    playback: Playback,
    is_video: bool,
    /// Должна ли запись играть.
    is_on: bool,
    is_over: bool,
    /// Куда перейти, как только файл откроется, в секундах.
    wanted: Option<f64>,
    started: Option<Instant>,
}

/// Открытые записи текущего слайда. Уход со слайда их закрывает.
#[derive(Default)]
pub(crate) struct Tracks {
    own: Vec<Playing>,
    /// Файлы, вынутые из презентации за этот показ.
    files: HashMap<String, Taken>,
    /// Система не открыла эту запись.
    broken: Option<Place>,
}

impl Tracks {
    /// Выполняет команду. Запись открывается при первом запуске.
    pub fn run<'a>(
        &mut self,
        (model, file): (&'a Presentation, Parts<'_, 'a>),
        extracted: &mut Extracted,
        place: Place,
        act: Act,
    ) -> Result<(), Trouble> {
        if let Some(known) = self.own.iter_mut().find(|own| own.place == place) {
            known.act(act);
            return Ok(());
        }
        if matches!(act, Act::Pause | Act::Stop) {
            return Ok(());
        }
        let shape = model.shape(place.0, place.1).ok();
        let Some(track) = shape.and_then(|shape| shape.track.as_ref()) else {
            return Ok(());
        };
        let Taken {
            path,
            is_video,
            size,
        } = match self.files.get(&track.resource) {
            Some(known) => known.clone(),
            None => {
                let recording = stored(model, file, track);
                // Язык сообщения о файле выбран ещё при чтении.
                let recording = recording.map_err(|error| Trouble::Content(error.to_string()))?;
                let known = Taken {
                    path: extracted.put(&recording).map_err(Trouble::Folder)?,
                    is_video: recording.is_video,
                    size: recording.size,
                };
                self.files.insert(track.resource.clone(), known.clone());
                known
            }
        };
        let mut player = match Player::open(&path, is_video, size) {
            Ok(player) => player,
            Err(MediaError::Unsupported) => {
                self.broken = Some(place);
                return Ok(());
            }
            Err(error) => return Err(Trouble::Media(error)),
        };
        player.set_volume(track.playback.volume as f32 / LOUD);
        let mut own = Playing {
            place,
            player,
            texture: None,
            playback: track.playback,
            is_video,
            is_on: false,
            is_over: false,
            wanted: None,
            started: None,
        };
        let from = match act {
            Act::Play(from) => from,
            _ => 0,
        };
        own.act(Act::Play(from));
        self.own.push(own);
        Ok(())
    }

    /// Обновляет записи перед кадром показа. Возвращает запись, которую
    /// система открыть не смогла.
    pub fn refresh(&mut self, ctx: &Context, slide: Option<SlideId>) -> Option<Place> {
        self.own.retain(|own| Some(own.place.0) == slide);
        let mut broken = self.broken.take();
        self.own.retain_mut(|own| {
            let is_alive = own.refresh(ctx);
            if !is_alive {
                broken = Some(own.place);
            }
            is_alive
        });
        broken
    }

    pub fn films(&self) -> Films {
        let own = self.own.iter();
        own.map(|own| (own.place, own.film())).collect()
    }
}

impl Playing {
    fn first(&self) -> f64 {
        f64::from(self.playback.trim.0) / 1000.0
    }

    /// Где запись заканчивается с учётом обрезки, в секундах.
    fn last(&self) -> Option<f64> {
        let tail = f64::from(self.playback.trim.1) / 1000.0;
        let whole = self.player.duration()?;
        Some((whole - tail).max(self.first()))
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Play(from) => {
                self.wanted = Some(self.first() + f64::from(from) / 1000.0);
                self.is_on = true;
            }
            Act::Pause => self.is_on = false,
            Act::Resume => self.is_on = true,
            Act::Toggle => self.is_on = !self.is_on,
            Act::Stop => {
                self.is_on = false;
                self.wanted = Some(self.first());
            }
        }
        if self.is_on && self.is_over && self.wanted.is_none() {
            self.wanted = Some(self.first());
        }
        if self.wanted.is_some() {
            self.is_over = false;
        }
    }

    /// Приводит проигрыватель к нужному состоянию. `false` — файл не открылся.
    fn refresh(&mut self, ctx: &Context) -> bool {
        let state = self.player.state();
        match state {
            State::Failed => return false,
            State::Opening => {
                ctx.request_repaint_after(Duration::from_millis(30));
                return true;
            }
            _ => {}
        }
        let is_fresh = self.started.is_some_and(|since| since.elapsed() < START);
        let has_passed = self
            .last()
            .filter(|_| self.playback.trim.1 > 0)
            .is_some_and(|last| self.player.position() >= last);
        let is_over = !is_fresh && (state == State::Over || has_passed);
        if self.is_on && self.wanted.is_none() && is_over {
            match self.playback.loops {
                true => self.wanted = Some(self.first()),
                false => (self.is_on, self.is_over) = (false, true),
            }
        }
        let is_moved = match self.wanted.take() {
            Some(time) => self.player.seek(time).is_ok(),
            None => false,
        };
        if self.is_on && (is_moved || state == State::Paused) {
            if self.player.play().is_err() {
                return false;
            }
            if is_moved || self.started.is_none() {
                self.started = Some(Instant::now());
            }
        } else if !self.is_on && state == State::Running {
            self.player.pause();
        }
        if let Some(frame) = self.player.frame() {
            let image = ColorImage::from_rgba_unmultiplied(frame.size, &frame.rgba);
            match &mut self.texture {
                Some(texture) => texture.set(image, TextureOptions::LINEAR),
                None => {
                    let texture = ctx.load_texture("film", image, TextureOptions::LINEAR);
                    self.texture = Some(texture);
                }
            }
        }
        match (self.is_on, self.is_video) {
            (true, true) => ctx.request_repaint(),
            // Звуку хватает движения указателя времени.
            (true, false) => ctx.request_repaint_after(Duration::from_millis(100)),
            (false, _) => {}
        }
        true
    }

    fn film(&self) -> Film {
        let first = self.first();
        let time = |at: f64| ((at - first) * 1000.0).max(0.0);
        Film {
            still: self.texture.clone().map(Still),
            is_running: self.is_on,
            position: time(self.player.position()),
            duration: self.last().map(time),
        }
    }
}
