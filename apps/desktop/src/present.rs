//! Показ слайдов: на весь экран или в отдельном окне с экраном докладчика.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{CentralPanel, Context, Ui, ViewportBuilder, ViewportCommand, ViewportId};
use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize};
use ro_media::{Recorder, Sound};
use ro_shell::actions::{self, ShowAction, SlideAction};
use ro_shell::{Action, TabId};
use ro_slides::{Media, Recording, Selection, SlideId, Timing};
use ro_slides_view::{Begin, ShowEvent, SlideShow, Take};

use crate::app::App;
use crate::dialogs::Question;
use crate::tracks::Tracks;
use crate::views::View;

/// Сколько мониторов перебирает кнопка «Другой экран».
const SCREENS: usize = 4;

/// Откуда и как начать показ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    First,
    Current,
    /// Листание в текущем окне без переключения экрана.
    Reading,
    /// С текущего слайда, с заметками на этом экране.
    Presenter,
    /// Произвольный показ с этим номером.
    Custom(u32),
    /// С начала, с замером времени слайдов.
    Rehearsal,
    /// То же вместе с голосом докладчика.
    Recording,
}

impl Opening {
    fn enters_fullscreen(self, already_full: bool) -> bool {
        !already_full && !matches!(self, Self::Reading | Self::Presenter)
    }
}

/// Что записано за показ.
#[derive(Debug, Clone, PartialEq)]
pub struct Takes {
    pub timings: Vec<Timing>,
    pub voices: Vec<(SlideId, Recording)>,
}

pub struct Present {
    tab: TabId,
    show: SlideShow,
    /// При выходе возвращаем окно только из режима, включённого показом.
    entered_fullscreen: bool,
    /// Монитор окна слушателей. Без него показ занимает главное окно.
    audience: Option<usize>,
    /// Включённый микрофон и время показа, когда его включили.
    recorder: Option<(Recorder, f64)>,
    /// Звук и видео, которые играют на слайде.
    tracks: Tracks,
}

/// Окно зрителей. Показ может идти в нескольких окнах программы.
fn audience(ctx: &Context) -> ViewportId {
    ViewportId::from_hash_of(("audience", ctx.viewport_id()))
}

/// Местное время часами и минутами.
fn clock() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let minutes = since.unwrap_or_default().as_secs() as i64 / 60;
    let minutes = (minutes + i64::from(ro_host::utc_offset_minutes())).rem_euclid(1440);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Делит звук по слайдам. `since` — время показа, когда включили микрофон.
fn voices(
    sound: &Sound,
    takes: &[Take],
    since: f64,
    language: Language,
) -> Result<Vec<(SlideId, Recording)>, String> {
    if sound.is_silent() {
        let text = language.pick(
            "микрофон не передал звук, проверьте его в настройках системы",
            "the microphone gave no sound, check it in the system settings",
        );
        return Err(text.to_owned());
    }
    let own = takes.iter().map(|take| {
        let spans = take.spans.iter();
        let spans: Vec<_> = spans.map(|(from, to)| (from - since, to - since)).collect();
        (take.timing.slide, sound.parts(&spans))
    });
    let own = own.filter(|(_, sound)| !sound.is_silent());
    let own = own.map(|(slide, sound)| {
        let recording = Recording {
            media: Media {
                extension: "wav",
                bytes: sound.wav().into(),
            },
            is_video: false,
            size: None,
            duration: Some(sound.duration()),
        };
        (slide, recording)
    });
    Ok(own.collect())
}

impl App {
    pub(crate) fn start_show(&mut self, ctx: &Context, opening: Opening) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Slides(opened) = &tab.document else {
            return;
        };
        let id = tab.id();
        let current = opened.session.selection().slide;
        let from = match opening {
            Opening::First | Opening::Rehearsal | Opening::Recording => Begin::Beginning,
            Opening::Current | Opening::Presenter | Opening::Reading => Begin::Slide(current),
            Opening::Custom(id) => Begin::Custom(id),
        };
        let Some(show) = SlideShow::start(opened.session.model(), from) else {
            let language = self.window.language;
            self.complain(language.pick(
                "нет слайдов для показа: все скрыты",
                "there are no slides to show: all of them are hidden",
            ));
            return;
        };
        let show = match opening {
            Opening::Rehearsal => show.timed(false),
            Opening::Recording => show.timed(true),
            Opening::Reading => show.reading(),
            _ => show,
        };
        let recorder = match opening {
            Opening::Recording => match self.listen() {
                Ok(recorder) => Some((recorder, ctx.input(|input| input.time) * 1000.0)),
                Err(reason) => return self.complain(&reason),
            },
            _ => None,
        };
        let is_presenter = opening == Opening::Presenter;
        let was_full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let entered_fullscreen = opening.enters_fullscreen(was_full);
        self.present = Some(Present {
            tab: id,
            show,
            entered_fullscreen,
            // Проектор обычно второй монитор. Если он один, окно слушателей
            // остаётся обычным.
            audience: is_presenter.then_some(1),
            recorder,
            tracks: Tracks::default(),
        });
        if entered_fullscreen {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        }
    }

    pub(crate) fn show_slides(&mut self, ui: &mut Ui) {
        let Some(mut present) = self.present.take() else {
            return;
        };
        self.view(present.tab);
        let language = self.window.language;
        let view = self.views.get_mut(&present.tab);
        let tab = self.window.tab_mut(present.tab);
        let (Some(View::Slides(view)), Some(tab)) = (view, tab) else {
            return;
        };
        let OpenDocument::Slides(opened) = &mut tab.document else {
            return;
        };
        let file = Arc::clone(&opened.file);
        let resource = |name: &str| file.resource(name);
        let model = opened.session.model();
        let last = present.show.slide(model);
        let now = ui.input(|input| input.time) * 1000.0;
        let ctx = ui.ctx().clone();
        let broken = present.tracks.refresh(&ctx, last);
        let show = &mut present.show;
        show.films = present.tracks.films();
        show.plays_media |= view.plays_media;
        if let Some((slide, shape)) = broken
            && let Ok(shape) = model.shape(slide, shape)
        {
            // Система не знает этого вида записи.
            show.ask_outside(slide, shape);
        }
        let kit = &mut self.shared.kit;
        let event = match present.audience {
            None => {
                let panel = CentralPanel::no_frame()
                    .show(ui, |ui| show.show(ui, kit, view, model, &resource, now));
                panel.inner
            }
            Some(monitor) => {
                let time = clock();
                let panel = CentralPanel::no_frame().show(ui, |ui| {
                    show.console(ui, kit, view, model, &resource, &time, now)
                });
                let title = language.pick("Показ слайдов", "Slide show");
                let builder = ViewportBuilder::default()
                    .with_title(format!("{title} — RustOffice"))
                    .with_inner_size([960.0, 540.0])
                    .with_monitor(monitor);
                let shown = ctx.show_viewport_immediate(audience(&ctx), builder, |ui, _| {
                    let is_closed = ui.input(|input| input.viewport().close_requested());
                    let panel = CentralPanel::no_frame()
                        .show(ui, |ui| show.show(ui, kit, view, model, &resource, now));
                    match is_closed {
                        true => ShowEvent::Finished,
                        false => panel.inner,
                    }
                });
                // Просьба с любого экрана важнее продолжения.
                match panel.inner {
                    ShowEvent::Running => shown,
                    event => event,
                }
            }
        };
        match event {
            ShowEvent::Finished => {}
            ShowEvent::Running => {
                self.present = Some(present);
                return;
            }
            ShowEvent::NextScreen => {
                let next = present.audience.map_or(0, |screen| (screen + 1) % SCREENS);
                present.audience = Some(next);
                ctx.send_viewport_cmd_to(audience(&ctx), ViewportCommand::SetMonitor(next));
                self.present = Some(present);
                return;
            }
            ShowEvent::Media(slide, shape, act) => {
                view.plays_media = true;
                let extracted = &mut self.shared.extracted;
                let result = present
                    .tracks
                    .run((model, &resource), extracted, (slide, shape), act);
                self.present = Some(present);
                if let Err(reason) = result {
                    self.complain(&reason.localize(language));
                }
                return;
            }
            ShowEvent::Play(slide, shape) => {
                let tab = present.tab;
                self.present = Some(present);
                self.play_recording(&ctx, tab, slide, shape);
                return;
            }
            ShowEvent::Open(address) => {
                if ro_host::open_link(&address).is_err() {
                    self.complain(language.pick(
                        "не удалось открыть ссылку в браузере",
                        "could not open the link in a browser",
                    ));
                }
                self.present = Some(present);
                return;
            }
        }
        let takes = present.show.takes(model, now);
        // Редактор продолжает с последнего показанного слайда.
        if let Some(slide) = last {
            opened.session.select(Selection::slide(slide));
        }
        self.wants_focus = true;
        if present.entered_fullscreen {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        ui.ctx().request_repaint();
        let Some(takes) = takes.filter(|takes| !takes.is_empty()) else {
            return;
        };
        let voices = present.recorder.map(|(recorder, since)| {
            let sound = recorder.finish();
            let sound = sound.map_err(|error| error.localize(language))?;
            voices(&sound, &takes, since, language)
        });
        let voices = voices.unwrap_or_else(|| Ok(Vec::new()));
        // Без голоса время слайдов всё равно пригодится.
        let voices = voices.unwrap_or_else(|reason| {
            self.complain(&reason);
            Vec::new()
        });
        let timings = takes.into_iter().map(|take| take.timing).collect();
        let takes = Box::new(Takes { timings, voices });
        self.ask(&ctx, Question::Takes(present.tab, takes));
    }

    /// Включает микрофон.
    fn listen(&mut self) -> Result<Recorder, String> {
        let folder = self.shared.extracted.folder();
        let folder = folder.map_err(|error| error.to_string())?;
        Recorder::start(&folder).map_err(|error| error.localize(self.window.language))
    }

    /// Записывает время слайдов и голос одной отменяемой правкой.
    pub(crate) fn keep_takes(&mut self, id: TabId, takes: Takes) {
        let language = self.window.language;
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        // Свой голос показ запускает без вопроса.
        if let Some(View::Slides(view)) = self.views.get_mut(&id) {
            view.plays_media |= !takes.voices.is_empty();
        }
        let action = Action::from(SlideAction::Show(ShowAction::Record(
            takes.timings,
            takes.voices,
        )));
        if let Err(reason) = actions::run(&mut tab.document, &action, language) {
            self.complain(&reason);
        }
    }
}

#[test]
fn slideshow_only_owns_fullscreen_when_it_enters_it() {
    assert!(Opening::Current.enters_fullscreen(false));
    assert!(!Opening::Current.enters_fullscreen(true));
    for mode in [Opening::Presenter, Opening::Reading] {
        assert!(!mode.enters_fullscreen(false));
        assert!(!mode.enters_fullscreen(true));
    }
}
