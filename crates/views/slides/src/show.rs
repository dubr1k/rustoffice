//! Показ слайдов на весь экран или чтение в окне.

mod reading;

use std::collections::{HashMap, VecDeque};

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, Painter, Pos2, Rect, Response, Sense, Ui, Vec2, vec2,
};
use ro_i18n::tr;
use ro_motion::{Act, Cue, Layer, Look, Moved, Player, Sheet, settled};
use ro_scene::place;
use ro_slides::{Link, Presentation, Shape, ShapeId, Show, Slide, SlideId, TransitionKind};
use ro_view_kit::{Drawn, Kit, Placing};

use crate::film::{self, Films, posed};
use crate::morph;
use crate::paint::{Artist, slide_points, to_screen};
use crate::pose::Pose;
use crate::presenter::Clock;
use crate::rehearsal::{Press, Rehearsal, Take};
use crate::view::SlidesView;

/// Через столько секунд без движения указатель скрывается.
const IDLE: f32 = 2.0;

/// Что просит показ у окна.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShowEvent {
    Running,
    Finished,
    /// Перенести окно слушателей на другой монитор.
    NextScreen,
    /// Пользователь подтвердил переход по адресу.
    Open(String),
    /// Команда звуку или видео внутри слайда.
    Media(SlideId, ShapeId, Act),
    /// Пользователь подтвердил запуск записи другой программой.
    Play(SlideId, ShapeId),
}

/// Действие вне программы, на которое нужно согласие.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    Link(String),
    /// Слайд, фигура и имя записи, которую откроет другая программа.
    Track(SlideId, ShapeId, String),
    /// Первая запись файла и команда для неё.
    Media(SlideId, Cue),
}

/// Вид всех анимированных фигур слайда.
pub(crate) type Looks = HashMap<ShapeId, Look>;

/// Экран вместо слайда.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Curtain {
    None,
    Black,
    White,
    /// Последний слайд пройден, на экране сообщение об окончании.
    Over,
}

/// С чего начинается показ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Begin {
    /// С начала, как задано в настройке показа.
    #[default]
    Beginning,
    /// С этого слайда по всей презентации.
    Slide(SlideId),
    /// Произвольный показ с этим номером.
    Custom(u32),
}

/// Идущий показ.
pub struct SlideShow {
    /// Создаётся в первом кадре: до него времени окна нет.
    pub(crate) player: Option<Player>,
    show: Show,
    pub(crate) curtain: Curtain,
    /// Последний вид прежнего слайда для перехода.
    before: Option<(usize, Looks)>,
    /// Набранный номер слайда.
    typed: String,
    /// О чём спрашивают докладчика.
    asked: Option<Asked>,
    /// Вопросы видны на экране докладчика, а не слушателям.
    pub(crate) is_presented: bool,
    /// Часы докладчика.
    pub(crate) clock: Clock,
    /// Слайд, к которому уже прокручена лента докладчика.
    pub(crate) seen: Option<usize>,
    /// Слайды сменяются сами, когда выходит их время.
    uses_timings: bool,
    reading: bool,
    /// Закадровый голос звучит. Поверх него новый не записывают.
    plays_voice: bool,
    /// Звук и видео запускаются без вопроса.
    pub plays_media: bool,
    /// Докладчик отказался от звука и видео. Щелчок по записи спросит снова.
    is_quiet: bool,
    /// Команды записям, которые ещё не дошли до окна.
    orders: VecDeque<(SlideId, Cue)>,
    /// Открытые записи. Их обновляет окно перед каждым кадром.
    pub films: Films,
    /// Замер времени слайдов.
    rehearsal: Option<Rehearsal>,
    /// Предпросмотр одного слайда в редакторе с номером предыдущего слайда.
    preview_from: Option<Option<usize>>,
}

impl SlideShow {
    /// `None` — показывать нечего: слайды скрыты или показа нет.
    pub fn start(model: &Presentation, from: Begin) -> Option<Self> {
        let options = &model.show_options;
        let usual = || {
            let custom = options.custom.and_then(|id| Show::custom(model, id));
            custom.or_else(|| Show::from_beginning(model))
        };
        let mut show = match from {
            Begin::Slide(slide) if !slide.is_page() => {
                Show::start(model, model.index_of(slide).ok()?)?
            }
            Begin::Slide(_) | Begin::Beginning => usual()?,
            Begin::Custom(id) => Show::custom(model, id)?,
        };
        show.loops = options.loops;
        Some(Self {
            uses_timings: options.uses_timings,
            reading: false,
            plays_voice: options.plays_voice,
            plays_media: false,
            is_quiet: false,
            orders: VecDeque::new(),
            films: Films::new(),
            rehearsal: None,
            preview_from: None,
            player: None,
            show,
            curtain: Curtain::None,
            before: None,
            typed: String::new(),
            asked: None,
            is_presented: false,
            clock: Clock::default(),
            seen: None,
        })
    }

    /// Репетиция: слайды меняет докладчик, а показ измеряет их время.
    /// `is_voiced` — вместе с ней записывается голос.
    pub fn timed(self, is_voiced: bool) -> Self {
        Self {
            uses_timings: false,
            plays_voice: false,
            rehearsal: Some(Rehearsal::new(is_voiced)),
            ..self.once()
        }
    }

    /// Время слайдов после репетиции.
    pub fn takes(&mut self, model: &Presentation, now: f64) -> Option<Vec<Take>> {
        Some(self.rehearsal.take()?.finish(model, now))
    }

    /// Показ, который не начинается заново.
    pub(crate) fn once(mut self) -> Self {
        self.show.loops = false;
        self
    }

    /// Предпросмотр одного слайда на холсте редактора.
    pub(crate) fn preview(model: &Presentation, slide: SlideId) -> Option<Self> {
        if slide.is_page() {
            return None;
        }
        let index = model.index_of(slide).ok()?;
        let mut show = Self::start(model, Begin::Slide(slide))?.once();
        show.uses_timings = false;
        show.preview_from = Some(index.checked_sub(1));
        Some(show)
    }

    pub fn slide(&self, model: &Presentation) -> Option<SlideId> {
        self.current().slide(model).map(|slide| slide.id)
    }

    pub(crate) fn current(&self) -> &Show {
        self.player.as_ref().map_or(&self.show, Player::show)
    }

    /// Номер показанного слайда в презентации, начиная с нуля.
    pub(crate) fn index(&self) -> usize {
        self.current().index()
    }

    /// Запускает показ и меняет слайд, время которого вышло.
    pub(crate) fn ready(&mut self, model: &Presentation, now: f64) {
        let preview_from = self.preview_from;
        let player = self.player.get_or_insert_with(|| match preview_from {
            Some(from) => Player::preview(model, self.show.clone(), from, now),
            None => {
                let player = Player::new(model, self.show.clone(), now);
                match self.uses_timings {
                    true => player,
                    false => player.by_hand(),
                }
            }
        });
        self.clock.start(now);
        if let (Some(rehearsal), Some(slide)) = (&mut self.rehearsal, player.show().slide(model)) {
            rehearsal.enter(player.show().place(), slide.id, now);
        }
        let moves = player.moves_at().filter(|moves| now >= *moves);
        let slide = player.show().slide(model);
        while self.asked.is_none()
            && let Some(cue) = self.player.as_mut().and_then(|own| own.take_cue(now))
        {
            if let Some(slide) = slide.filter(|_| !self.is_quiet) {
                self.order(slide, cue);
            }
        }
        if moves.is_some() && self.curtain == Curtain::None {
            self.forward(model, now);
        }
    }

    /// Передаёт записи команду. Первый запуск в файле требует согласия, а
    /// запись вне файла открывает другая программа.
    fn order(&mut self, slide: &Slide, cue: Cue) {
        let Ok(shape) = slide.shape(cue.shape) else {
            return;
        };
        let Some(track) = &shape.track else {
            return;
        };
        if track.is_narration && !self.plays_voice {
            return;
        }
        let starts = !matches!(cue.act, Act::Pause | Act::Stop);
        if track.is_external {
            if starts {
                self.ask_outside(slide.id, shape);
            }
        } else if self.plays_media {
            self.orders.push_back((slide.id, cue));
        } else if starts {
            self.asked = Some(Asked::Media(slide.id, cue));
        }
    }

    /// Предлагает открыть запись другой программой.
    pub fn ask_outside(&mut self, slide: SlideId, shape: &Shape) {
        self.asked = Some(Asked::Track(slide, shape.id, shape.name.clone()));
    }

    /// Проигрывает анимацию одного слайда без щелчков. `false` — слайд пройден.
    pub(crate) fn rehearse(&mut self, model: &Presentation, slide: SlideId, now: f64) -> bool {
        self.ready(model, now);
        let active = self
            .player
            .as_mut()
            .is_some_and(|own| own.rehearse_slide(now));
        active && self.curtain == Curtain::None && self.slide(model) == Some(slide)
    }

    /// Рисует слайд и отвечает на клавиши. `now` — время в миллисекундах: у
    /// каждого окна часы свои, а показ на двух экранах общий.
    pub fn show<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        view: &mut SlidesView,
        model: &Presentation,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
        now: f64,
    ) -> ShowEvent {
        self.ready(model, now);
        let mut screen = ui.max_rect();
        if self.reading {
            let mut bar = screen;
            bar.min.y = (screen.bottom() - 36.).max(screen.top());
            screen.max.y = bar.top();
            if self.reading_bar(ui, kit, model, bar, now) {
                return ShowEvent::Finished;
            }
        }
        ui.painter().rect_filled(screen, 0.0, Color32::BLACK);
        let id = ui.scope_id().with("slide show");
        let response = ui.interact(screen, id, Sense::click());
        let page = fitted(model, screen);
        let event = self
            .keys(ui, model, now)
            .or_else(|| self.pointer(ui, model, &response, page, now));
        if let Some(event) = event {
            return event;
        }
        if !self.reading {
            self.hide_pointer(ui);
        }
        if let Some(slide) = model.slides.get(self.index()) {
            describe(&response, kit, self.curtain, self.index() + 1, slide);
        }
        if self.curtain == Curtain::White {
            ui.painter().rect_filled(screen, 0.0, Color32::WHITE);
        }
        self.draw(ui, kit, view, model, resource, page, now);
        if let Some(event) = self.measure(ui, model, kit, screen, now) {
            return event;
        }
        if self.is_presented {
            return ShowEvent::Running;
        }
        self.remote(ui, model, kit, page);
        self.question(ui, kit, screen)
    }

    /// Кнопки звука и видео под указателем.
    pub(crate) fn remote(&mut self, ui: &Ui, model: &Presentation, kit: &Kit, page: Rect) {
        if self.curtain != Curtain::None || self.asked.is_some() {
            return;
        }
        let Some(slide) = self.current().slide(model) else {
            return;
        };
        let scale = page.width() / slide_points(model).0;
        let order = film::remote(ui, kit.language, slide, &self.films, (page, scale));
        if let Some((shape, act)) = order {
            self.orders.push_back((slide.id, Cue { shape, act }));
        }
    }

    /// Панель репетиции и её кнопки.
    fn measure(
        &mut self,
        ui: &Ui,
        model: &Presentation,
        kit: &Kit,
        screen: Rect,
        now: f64,
    ) -> Option<ShowEvent> {
        let rehearsal = self.rehearsal.as_mut()?;
        match rehearsal.bar(ui, kit.language, screen, now)? {
            Press::Next => {
                let goes_on = self.forward(model, now);
                return (!goes_on).then_some(ShowEvent::Finished);
            }
            Press::Pause => rehearsal.toggle(now),
            Press::Repeat => {
                rehearsal.repeat(now);
                self.turn(model, now, |_| true);
            }
            Press::End => return Some(ShowEvent::Finished),
        }
        None
    }

    /// Рисует текущий кадр показа в прямоугольнике слайда.
    #[expect(clippy::too_many_arguments, reason = "кадр целиком")]
    pub(crate) fn draw<'a>(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        view: &mut SlidesView,
        model: &Presentation,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
        page: Rect,
        now: f64,
    ) {
        match self.curtain {
            Curtain::None => {}
            Curtain::White => {
                ui.painter().rect_filled(page, 0.0, Color32::WHITE);
                return;
            }
            Curtain::Black => {
                ui.painter().rect_filled(page, 0.0, Color32::BLACK);
                return;
            }
            Curtain::Over => {
                ui.painter().rect_filled(page, 0.0, Color32::BLACK);
                let text = kit.language.pick(
                    "Показ окончен. Щёлкните, чтобы выйти.",
                    "End of slide show. Click to exit.",
                );
                let at = page.center_top() + vec2(0.0, 24.0);
                let font = FontId::proportional(16.0);
                let color = Color32::from_gray(0xD0);
                ui.painter().text(at, Align2::CENTER_TOP, text, font, color);
                return;
            }
        }
        let Some(player) = &self.player else {
            return;
        };
        let Some(slide) = player.show().slide(model) else {
            return;
        };
        if player.is_moving(now) {
            ui.ctx().request_repaint();
        } else if let Some(moves) = player.moves_at() {
            let rest = ((moves - now) / 1000.0).max(0.0);
            let rest = std::time::Duration::from_secs_f64(rest.min(3600.0));
            ui.ctx().request_repaint_after(rest);
        }
        let looks = player.looks(model, now);
        let passage = player.passage(now);
        let kind = slide.transition.as_ref().and_then(|own| own.kind);
        let mut stage = Stage {
            ui,
            kit,
            view,
            model,
            resource,
            page,
            has_paper: true,
            films: Some(&self.films),
        };
        let Some(passage) = passage else {
            stage.slide(slide, &looks, &Layer::default());
            return;
        };
        let old = passage.from.and_then(|from| model.slides.get(from));
        if let Some(from) = passage.from
            && self.before.as_ref().is_none_or(|(known, _)| *known != from)
        {
            self.before = Some((from, settled(model, from)));
        }
        let empty = HashMap::new();
        let before = self.before.as_ref().map_or(&empty, |(_, looks)| looks);
        let frame = passage.frame;
        if let (Some(TransitionKind::Morph), Some(old), Some(new)) = (kind, old, &frame.new) {
            stage.morph(old, before, slide, &looks, new.opacity as f32);
            return;
        }
        ui.painter().rect_filled(page, 0.0, Color32::BLACK);
        if let Some(share) = frame.paper {
            // Фоны сменяются на месте, движется только содержимое.
            let papers = [(old, 1.0), (Some(slide), share as f32)];
            for (slide, paper) in papers {
                if let Some(slide) = slide {
                    stage.paint(slide, &|_| None, &Layer::default(), (paper, 0.0));
                }
            }
        }
        stage.has_paper = frame.paper.is_none();
        let old = old.zip(frame.old.as_ref());
        if let Some((old, layer)) = old.filter(|_| !frame.is_old_above) {
            stage.slide(old, before, layer);
        }
        if let Some(layer) = &frame.new {
            stage.slide(slide, &looks, layer);
        }
        if let Some((old, layer)) = old.filter(|_| frame.is_old_above) {
            stage.slide(old, before, layer);
        }
        if frame.flash > 0.0 {
            let white = Color32::WHITE.gamma_multiply(frame.flash as f32);
            ui.painter().rect_filled(page, 0.0, white);
        }
    }

    fn hide_pointer(&self, ui: &Ui) {
        let idle = ui.input(|input| input.pointer.time_since_last_movement());
        if self.asked.is_some() {
            return;
        }
        if idle > IDLE {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        } else {
            let rest = std::time::Duration::from_secs_f32(IDLE - idle + 0.05);
            ui.ctx().request_repaint_after(rest);
        }
    }

    /// `false` — после последнего слайда просят идти дальше.
    pub(crate) fn forward(&mut self, model: &Presentation, now: f64) -> bool {
        match self.curtain {
            Curtain::Over => return false,
            Curtain::Black | Curtain::White => {
                self.curtain = Curtain::None;
                return true;
            }
            Curtain::None => {}
        }
        let moved = self
            .player
            .as_mut()
            .map(|player| player.advance(model, now));
        match (moved, &mut self.rehearsal) {
            // Репетиция заканчивается вместе с последним слайдом.
            (Some(Moved::End), Some(_)) => return false,
            (Some(Moved::End), None) => self.curtain = Curtain::Over,
            (Some(Moved::Step), Some(rehearsal)) => rehearsal.step(now),
            _ => {}
        }
        true
    }

    pub(crate) fn backward(&mut self, model: &Presentation, now: f64) {
        // После окончания «назад» возвращает последний слайд.
        if self.curtain != Curtain::None {
            self.curtain = Curtain::None;
        } else if let Some(player) = &mut self.player {
            player.back(model, now);
        }
    }

    /// Переходит на другое место показа.
    pub(crate) fn turn(
        &mut self,
        model: &Presentation,
        now: f64,
        step: impl FnOnce(&mut Show) -> bool,
    ) {
        self.curtain = Curtain::None;
        if let Some(player) = &mut self.player {
            player.turn(model, now, step);
        }
    }

    /// Клавиши показа. Действуют на обоих экранах.
    pub(crate) fn keys(&mut self, ui: &Ui, model: &Presentation, now: f64) -> Option<ShowEvent> {
        let pressed =
            |keys: &[Key]| ui.input(|input| keys.iter().any(|key| input.key_pressed(*key)));
        if self.asked.is_some() {
            if pressed(&[Key::Escape]) {
                self.asked = None;
            }
            return None;
        }
        if pressed(&[Key::Escape]) {
            return Some(ShowEvent::Finished);
        }
        let typed = ui.input(|input| {
            let texts = input.events.iter().filter_map(|event| match event {
                egui::Event::Text(text) => Some(text.as_str()),
                _ => None,
            });
            texts.collect::<String>()
        });
        for letter in typed.chars() {
            match letter {
                '0'..='9' if self.typed.len() < 6 => self.typed.push(letter),
                'b' | 'B' | 'и' | 'И' | '.' => self.cover(Curtain::Black),
                'w' | 'W' | 'ц' | 'Ц' | ',' => self.cover(Curtain::White),
                _ => {}
            }
        }
        if pressed(&[Key::Enter])
            && let Ok(number) = std::mem::take(&mut self.typed).parse::<usize>()
        {
            if let Some(place) = number.checked_sub(1) {
                self.turn(model, now, |show| show.to_place(model, place));
            }
            return None;
        }
        let forward = [
            Key::ArrowRight,
            Key::ArrowDown,
            Key::PageDown,
            Key::Space,
            Key::Enter,
            Key::N,
        ];
        let backward = [
            Key::ArrowLeft,
            Key::ArrowUp,
            Key::PageUp,
            Key::Backspace,
            Key::P,
        ];
        if pressed(&forward) {
            self.typed.clear();
            if !self.forward(model, now) {
                return Some(ShowEvent::Finished);
            }
        } else if pressed(&backward) {
            self.typed.clear();
            self.backward(model, now);
        } else if pressed(&[Key::Home]) {
            self.turn(model, now, |show| show.to_first(model));
        } else if pressed(&[Key::End]) {
            self.turn(model, now, |show| show.to_last(model));
        }
        None
    }

    /// Щелчки по слайду: ссылка, анимация фигуры или следующий шаг.
    fn pointer(
        &mut self,
        ui: &Ui,
        model: &Presentation,
        response: &Response,
        page: Rect,
        now: f64,
    ) -> Option<ShowEvent> {
        if self.asked.is_some() {
            return None;
        }
        let scale = page.width() / slide_points(model).0;
        let point = response.hover_pos().or(response.interact_pointer_pos());
        let slide = self
            .player
            .as_ref()
            .and_then(|player| player.show().slide(model));
        let target = match (point, slide) {
            (Some(point), Some(slide)) if self.curtain == Curtain::None => {
                self.target(slide, point, page, scale)
            }
            _ => None,
        };
        if target.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.secondary_clicked() {
            self.backward(model, now);
            return None;
        }
        if !response.clicked() {
            return None;
        }
        match target {
            Some(Target::Trigger(shape)) => {
                if let Some(player) = &mut self.player {
                    player.trigger(shape, now);
                }
                return None;
            }
            Some(Target::Track(shape)) => {
                let act = Act::Toggle;
                if let Some(slide) = slide {
                    self.order(slide, Cue { shape, act });
                }
                return None;
            }
            Some(Target::Link(link)) => return self.follow(model, link, now),
            None => {}
        }
        let ignores = self
            .player
            .as_ref()
            .is_some_and(|own| !own.answers_clicks());
        if self.curtain == Curtain::None && ignores {
            return None;
        }
        self.typed.clear();
        (!self.forward(model, now)).then_some(ShowEvent::Finished)
    }

    /// Второе нажатие возвращает слайд.
    pub(crate) fn cover(&mut self, curtain: Curtain) {
        self.curtain = match self.curtain == curtain {
            true => Curtain::None,
            false => curtain,
        };
    }

    fn follow(&mut self, model: &Presentation, link: Link, now: f64) -> Option<ShowEvent> {
        match link {
            Link::Address(address) => self.asked = Some(Asked::Link(address)),
            Link::Slide(slide) => {
                if let Ok(index) = model.index_of(slide) {
                    self.turn(model, now, |show| show.to_slide(model, index));
                }
            }
            Link::Show(id, returns) => self.turn(model, now, |show| {
                let nested = show.nested(model, id, returns);
                let is_known = nested.is_some();
                if let Some(nested) = nested {
                    *show = nested;
                }
                is_known
            }),
            Link::Next => {
                self.forward(model, now);
            }
            Link::Previous => self.backward(model, now),
            Link::First => self.turn(model, now, |show| show.to_first(model)),
            Link::Last => self.turn(model, now, |show| show.to_last(model)),
            Link::End => return Some(ShowEvent::Finished),
            Link::Blocked => {}
        }
        None
    }

    /// Верхняя фигура под указателем, если у неё есть переход или анимация.
    fn target(&self, slide: &Slide, point: Pos2, page: Rect, scale: f32) -> Option<Target> {
        let placed = place(&slide.shapes);
        let found = placed.iter().rev().filter(|placed| {
            if placed.shape.is_narration() {
                return false;
            }
            let rect = to_screen(page.min, scale, &placed.rect);
            rect.contains(point)
        });
        for own in found {
            let shape = own.shape;
            let player = self.player.as_ref();
            if player.is_some_and(|player| player.has_trigger(own.owner.id)) {
                return Some(Target::Trigger(own.owner.id));
            }
            if own.owner.track.is_some() {
                return Some(Target::Track(own.owner.id));
            }
            let link = shape.link.clone().or_else(|| text_link(shape));
            if let Some(link) = link.filter(|link| *link != Link::Blocked) {
                return Some(Target::Link(link));
            }
            if !shape.look.is_empty() || shape.resource.is_some() {
                // Непрозрачная фигура закрывает то, что под ней.
                return None;
            }
        }
        None
    }

    /// Адрес и запись из файла открываются только после согласия.
    pub(crate) fn question(&mut self, ui: &mut Ui, kit: &Kit, screen: Rect) -> ShowEvent {
        let Some(asked) = self.asked.clone() else {
            let order = self.orders.pop_front();
            return order.map_or(ShowEvent::Running, |(slide, cue)| {
                ui.ctx().request_repaint();
                ShowEvent::Media(slide, cue.shape, cue.act)
            });
        };
        let language = kit.language;
        let (title, detail, answer) = match &asked {
            Asked::Link(address) => (
                language.pick("Открыть адрес в браузере?", "Open this address?"),
                address.clone(),
                ShowEvent::Open(address.clone()),
            ),
            Asked::Track(slide, shape, name) => (
                language.pick(
                    "Запустить запись в проигрывателе?",
                    "Open this recording in a player?",
                ),
                name.clone(),
                ShowEvent::Play(*slide, *shape),
            ),
            Asked::Media(slide, cue) => (
                language.pick(
                    "Проигрывать звук и видео этой презентации?",
                    "Play the audio and video of this deck?",
                ),
                language
                    .pick(
                        "Файлы откроет сама система. Соглашайтесь, если доверяете автору.",
                        "The system opens these files. Agree if you trust the author.",
                    )
                    .to_owned(),
                ShowEvent::Media(*slide, cue.shape, cue.act),
            ),
        };
        let is_media = matches!(asked, Asked::Media(..));
        let (yes, no) = match is_media {
            true => (
                language.pick("Проигрывать", "Play"),
                language.pick("Без звука и видео", "Skip"),
            ),
            false => (
                language.pick("Открыть", "Open"),
                language.pick("Не открывать", "Do not open"),
            ),
        };
        let mut event = ShowEvent::Running;
        let area = egui::Area::new(ui.scope_id().with("show question"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -32.0))
            .constrain_to(screen);
        area.show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(screen.width() * 0.6);
                ui.label(title);
                let detail = match is_media {
                    true => egui::RichText::new(detail),
                    false => egui::RichText::new(detail).monospace(),
                };
                ui.add(egui::Label::new(detail).wrap());
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        self.asked = None;
                        self.plays_media |= is_media;
                        event = answer;
                    }
                    if ui.button(no).clicked() {
                        self.asked = None;
                        self.is_quiet |= is_media;
                    }
                });
            });
        });
        event
    }
}

enum Target {
    Trigger(ShapeId),
    Track(ShapeId),
    Link(Link),
}

/// Ссылка в тексте фигуры, если она там одна.
pub(crate) fn text_link(shape: &Shape) -> Option<Link> {
    let runs = shape.text.iter().flatten().flat_map(|line| &line.runs);
    let mut links = runs.filter_map(|run| run.link.as_ref());
    let first = links.next()?;
    links.all(|link| link == first).then(|| first.clone())
}

/// Всё, что нужно, чтобы нарисовать слайд на экране показа.
pub(crate) struct Stage<'s, 'r> {
    pub ui: &'s Ui,
    pub kit: &'s mut Kit,
    pub view: &'s mut SlidesView,
    pub model: &'s Presentation,
    pub resource: &'s dyn Fn(&str) -> Option<&'r [u8]>,
    pub page: Rect,
    /// Рисовать ли фон вместе с фигурами макета.
    pub has_paper: bool,
    /// Кадры записей. Без них видны заставки.
    pub films: Option<&'s Films>,
}

/// Наибольший слайд, который помещается в области.
pub(crate) fn fitted(model: &Presentation, area: Rect) -> Rect {
    let (width, height) = slide_points(model);
    let scale = (area.width() / width).min(area.height() / height);
    let size = vec2(width, height) * scale;
    Rect::from_center_size(area.center(), size)
}

impl Stage<'_, '_> {
    /// Слайд с анимацией, сдвигом и прозрачностью перехода.
    pub fn slide(&mut self, slide: &Slide, looks: &Looks, layer: &Layer) {
        let pose = |shape: &Shape| match looks.get(&shape.id) {
            Some(look) => Pose::from_look(look),
            None => Some(Pose::default()),
        };
        let opacity = layer.opacity as f32;
        let paper = if self.has_paper { opacity } else { 0.0 };
        self.paint(slide, &pose, layer, (paper, opacity));
    }

    fn paint(
        &mut self,
        slide: &Slide,
        pose: &dyn Fn(&Shape) -> Option<Pose>,
        layer: &Layer,
        (paper, opacity): (f32, f32),
    ) {
        let size = self.page.size();
        let shift = vec2(layer.shift.0 as f32, layer.shift.1 as f32) * size;
        let grown = layer.scale as f32;
        let page = Rect::from_center_size(self.page.center() + shift, size * grown);
        let ctx = self.ui.ctx().clone();
        // Уезжающий слайд не должен выходить на поля экрана.
        let clip = self.page.intersect(self.ui.clip_rect());
        let painter = self.ui.painter().with_clip_rect(clip);
        let mut artist = Artist {
            ctx: &ctx,
            painter,
            fonts: &mut self.kit.fonts,
            pictures: &mut self.view.pictures,
            vectors: &mut self.view.vectors,
            resource: self.resource,
            deck: self.model,
            language: self.kit.language,
            origin: page.min,
            scale: page.width() / slide_points(self.model).0,
            is_editing: false,
            proof: None,
            flat: None,
            pose: None,
            opacity,
            paper,
        };
        let films = self.films;
        let shown = |shape: &Shape| {
            let film = films.and_then(|films| films.get(&(slide.id, shape.id)));
            posed(shape, film, pose)
        };
        artist.pose = Some(&shown);
        let start = artist.mark();
        artist.slide(self.model, slide);
        if !layer.sheets.is_empty() {
            let drawn = artist.taken(start);
            stand(&artist.painter, &drawn, &layer.sheets, self.page);
        } else if let Some(areas) = &layer.areas {
            let at = |x: f64, y: f64| page.min + vec2(x as f32, y as f32) * page.size();
            let clips = areas.iter().map(|area| {
                Rect::from_min_max(at(area.left, area.top), at(area.right, area.bottom))
            });
            artist.split(start, &clips.collect::<Vec<_>>());
        }
    }

    /// Одинаковые фигуры переезжают на новые места, остальные растворяются.
    fn morph(&mut self, old: &Slide, before: &Looks, new: &Slide, looks: &Looks, share: f32) {
        let pairs = morph::pairs(old, new);
        let whole = Layer::default();
        let page = Vec2::from(slide_points(self.model));
        let leaving = |shape: &Shape| {
            let is_kept = pairs.values().any(|known| known.id == shape.id);
            let own = match before.get(&shape.id) {
                Some(look) => Pose::from_look(look)?,
                None => Pose::default(),
            };
            (!is_kept).then_some(Pose {
                opacity: own.opacity * (1.0 - share),
                ..own
            })
        };
        self.paint(old, &leaving, &whole, (1.0, 1.0));
        let arriving = |shape: &Shape| match pairs.get(&shape.id) {
            Some(from) => Some(morph::between(from, shape, share, page)),
            None => {
                let own = match looks.get(&shape.id) {
                    Some(look) => Pose::from_look(look)?,
                    None => Pose::default(),
                };
                Some(Pose {
                    opacity: own.opacity * share,
                    ..own
                })
            }
        };
        self.paint(new, &arriving, &whole, (share, 1.0));
    }
}

/// Ставит части нарисованного слайда на их места в пространстве.
fn stand(painter: &Painter, drawn: &Drawn, sheets: &[Sheet], page: Rect) {
    let size = page.size();
    let aspect = f64::from(size.x / size.y);
    for sheet in sheets.iter().filter(|sheet| sheet.is_facing(aspect)) {
        let map = |at: Pos2| {
            let from = (at - page.min) / size;
            let place = (f64::from(from.x), f64::from(from.y));
            let (x, y) = sheet.place(place, aspect);
            page.min + vec2(x as f32, y as f32) * size
        };
        let at = |x: f64, y: f64| page.min + vec2(x as f32, y as f32) * size;
        let area = &sheet.area;
        let edge = Rect::from_min_max(at(area.left, area.top), at(area.right, area.bottom));
        drawn.part(edge).paint(
            painter,
            &Placing {
                map: &map,
                is_parallel: false,
                light: sheet.light() as f32,
            },
        );
    }
}

/// Сведения для программ чтения с экрана.
fn describe(response: &Response, kit: &Kit, curtain: Curtain, number: usize, slide: &Slide) {
    let language = kit.language;
    response.widget_info(|| {
        let text = match curtain {
            Curtain::Over => language
                .pick("Показ окончен", "End of slide show")
                .to_owned(),
            Curtain::Black | Curtain::White => language
                .pick("Слайд закрыт", "The slide is covered")
                .to_owned(),
            Curtain::None => {
                let text = read_aloud(slide);
                tr!(language, "Слайд {number}. {text}", "Slide {number}. {text}")
            }
        };
        egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, text)
    });
}

fn read_aloud(slide: &Slide) -> String {
    let texts = slide.shapes.iter().map(|shape| shape.plain_text());
    let texts: Vec<String> = texts.filter(|text| !text.is_empty()).collect();
    texts.join("\n")
}
