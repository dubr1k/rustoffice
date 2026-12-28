//! Ход показа: слайды, щелчки, время и анимация.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use ro_slides::{
    Change, Effect, EffectClass, Part, Presentation, Shape, ShapeId, Show, TextUnit, Transition,
};

use crate::schedule::{Schedule, Step};
use crate::state::{Place, State};
use crate::transition::{Frame, frame};

/// Что произошло после щелчка.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// Начался следующий шаг анимации.
    Step,
    Slide,
    /// Последний слайд пройден.
    End,
}

/// Вид фигуры вместе с её абзацами.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub whole: State,
    /// Вид фона фигуры, если он анимирован отдельно от текста.
    pub background: Option<State>,
    /// Абзацы, у которых есть собственные эффекты.
    pub paragraphs: HashMap<u32, State>,
    /// Слова или буквы абзацев, которые движутся по очереди.
    pub pieces: BTreeMap<u32, Vec<Piece>>,
}

/// Часть текста со своим видом.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// Номера символов в абзаце.
    pub range: Range<usize>,
    /// Место в тексте фигуры, считая буквы и считая слова.
    letter: usize,
    word: usize,
    pub state: State,
}

/// Переход, который идёт сейчас.
pub struct Passage {
    /// Номер прежнего слайда. У первого слайда его нет.
    pub from: Option<usize>,
    pub frame: Frame,
}

/// Команда записи на слайде.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cue {
    pub shape: ShapeId,
    pub act: Act,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Играть с этой миллисекунды.
    Play(u32),
    Pause,
    Resume,
    /// Остановить играющую, запустить стоящую.
    Toggle,
    Stop,
}

impl Act {
    /// Команды из [`Change::Command`]. Неизвестная ничего не делает.
    fn of(name: &str) -> Option<Self> {
        let from = name.strip_prefix("playFrom(");
        if let Some(from) = from.and_then(|rest| rest.strip_suffix(')')) {
            let from: f64 = from.trim().parse().unwrap_or(0.0);
            return Some(Self::Play((from * 1000.0) as u32));
        }
        Some(match name {
            "play" => Self::Play(0),
            "pause" => Self::Pause,
            "resume" => Self::Resume,
            "togglePause" => Self::Toggle,
            "stop" => Self::Stop,
            _ => return None,
        })
    }
}

/// Идущий показ. Время задаёт вызывающий, в миллисекундах.
#[derive(Debug, Clone)]
pub struct Player {
    show: Show,
    /// Слайд, с которого пришли.
    from: Option<usize>,
    /// Когда появился слайд.
    entered: f64,
    schedule: Schedule,
    effects: Vec<Effect>,
    transition: Option<Transition>,
    /// Когда начался каждый пройденный шаг. Первый — вместе со слайдом.
    started: Vec<f64>,
    triggered: HashMap<ShapeId, Vec<f64>>,
    /// Команды записям от начатых шагов и время, когда их пора выполнить.
    cues: Vec<(f64, Cue)>,
    /// Слайды меняет только докладчик, их время не действует.
    is_manual: bool,
}

impl Player {
    pub fn new(deck: &Presentation, show: Show, now: f64) -> Self {
        let mut player = Self {
            show,
            from: None,
            entered: now,
            schedule: Schedule::default(),
            effects: Vec::new(),
            transition: None,
            started: Vec::new(),
            triggered: HashMap::new(),
            cues: Vec::new(),
            is_manual: false,
        };
        player.enter(deck, None, now);
        player
    }

    /// Предпросмотр одного слайда в редакторе с переходом от предыдущего слайда.
    pub fn preview(deck: &Presentation, show: Show, from: Option<usize>, now: f64) -> Self {
        let mut player = Self {
            show,
            from: None,
            entered: now,
            schedule: Schedule::default(),
            effects: Vec::new(),
            transition: None,
            started: Vec::new(),
            triggered: HashMap::new(),
            cues: Vec::new(),
            is_manual: true,
        };
        let from = from.filter(|index| *index < deck.slides.len() && *index != player.show.index());
        player.enter(deck, from, now);
        player
    }

    /// Показ, который не меняет слайды сам и всегда отвечает на щелчок.
    pub fn by_hand(mut self) -> Self {
        self.is_manual = true;
        self
    }

    /// Шагает по анимации текущего слайда при проверке в редакторе, не переходя
    /// на следующий слайд. Возвращает `false`, когда все шаги и переходы показаны.
    pub fn rehearse_slide(&mut self, now: f64) -> bool {
        const LEAD_MS: f64 = 220.0;
        const STEP_MIN_MS: f64 = 320.0;
        let has_clicks = self.schedule.steps.len() > 1 || !self.schedule.triggers.is_empty();
        let step_hold = |step: &Step, is_click: bool| -> f64 {
            if step.effects.is_empty() {
                return 0.0;
            }
            let hides = step
                .effects
                .iter()
                .any(|(index, _)| self.effects.get(*index).is_some_and(Effect::hides));
            let base = f64::from(step.length);
            let shown = if is_click {
                base.max(STEP_MIN_MS)
            } else {
                base
            };
            if hides {
                (base + LEAD_MS).max(shown)
            } else {
                shown
            }
        };
        let mut ready_at = self.entered + self.passage_length();
        if self.started.len() == 1
            && has_clicks
            && self.passage_length() == 0.0
            && self
                .schedule
                .steps
                .first()
                .is_none_or(|s| s.effects.is_empty())
        {
            ready_at = ready_at.max(self.entered + LEAD_MS);
        }
        for (index, (&started, step)) in self.started.iter().zip(&self.schedule.steps).enumerate() {
            ready_at = ready_at.max(started + step_hold(step, index > 0));
        }
        for (shape, started) in &self.triggered {
            let steps = self
                .schedule
                .triggers
                .iter()
                .find(|(known, _)| known == shape)
                .into_iter()
                .flat_map(|(_, steps)| steps);
            for (&time, step) in started.iter().zip(steps) {
                ready_at = ready_at.max(time + step_hold(step, true));
            }
        }
        if now < ready_at {
            return true;
        }
        if self.started.len() < self.schedule.steps.len() {
            let step = self.schedule.steps.get(self.started.len());
            let cues = self.recordings(step, now);
            self.cues.extend(cues);
            self.started.push(now);
            return true;
        }
        for (shape, steps) in &self.schedule.triggers {
            let done = self.triggered.get(shape).map_or(0, Vec::len);
            if done < steps.len() {
                let shape = *shape;
                self.trigger(shape, now);
                return true;
            }
        }
        false
    }

    pub fn show(&self) -> &Show {
        &self.show
    }

    /// Готовит анимацию слайда, на который перешли.
    fn enter(&mut self, deck: &Presentation, from: Option<usize>, now: f64) {
        let slide = self.show.slide(deck);
        let known = slide.map(|slide| slide.effects.as_slice());
        // Эффект удалённой фигуры ничего не показывает и щелчка не ждёт.
        let is_alive = |effect: &&Effect| slide.is_some_and(|slide| slide.plays(effect));
        let known = known.unwrap_or_default().iter().filter(is_alive);
        self.effects = known.cloned().collect();
        let length = |effect: &Effect| match slide {
            Some(slide) => slide.effect_length(effect),
            None => effect.length(),
        };
        self.schedule = Schedule::new(&self.effects, &length);
        self.transition = slide.and_then(|slide| slide.transition.clone());
        self.from = from;
        self.entered = now;
        self.started = vec![now + self.passage_length()];
        self.triggered.clear();
        self.cues = self.recordings(self.schedule.steps.first(), self.started[0]);
    }

    /// Команды записям на шаге, который начинается в это время.
    fn recordings(&self, step: Option<&Step>, started: f64) -> Vec<(f64, Cue)> {
        let effects = step.into_iter().flat_map(|step| &step.effects);
        let effects = effects.filter_map(|(index, begin)| {
            let own = self.effects.get(*index)?;
            (own.class == EffectClass::Media).then_some((own, begin))
        });
        let own = effects.flat_map(|(effect, begin)| {
            effect.actions.iter().filter_map(move |action| {
                let Change::Command { name } = &action.change else {
                    return None;
                };
                let cue = Cue {
                    shape: effect.shape,
                    act: Act::of(name)?,
                };
                Some((started + f64::from(begin.saturating_add(action.begin)), cue))
            })
        });
        own.collect()
    }

    /// Команда записи, время которой пришло. Каждая сообщается один раз.
    pub fn take_cue(&mut self, now: f64) -> Option<Cue> {
        let due = self.cues.iter().position(|(time, _)| *time <= now)?;
        Some(self.cues.remove(due).1)
    }

    fn passage_length(&self) -> f64 {
        let kind = self.transition.as_ref().filter(|own| own.kind.is_some());
        kind.map_or(0.0, |own| f64::from(own.duration))
    }

    /// Щелчок или клавиша «вперёд».
    pub fn advance(&mut self, deck: &Presentation, now: f64) -> Moved {
        if now < self.entered + self.passage_length() {
            // Щелчок во время перехода заканчивает его.
            self.entered = now - self.passage_length();
            let early = self.started[0] - now;
            self.cues.iter_mut().for_each(|(time, _)| *time -= early);
            self.started = vec![now];
        }
        if self.started.len() < self.schedule.steps.len() {
            let step = self.schedule.steps.get(self.started.len());
            let cues = self.recordings(step, now);
            self.cues.extend(cues);
            self.started.push(now);
            return Moved::Step;
        }
        let from = self.show.index();
        match self.show.advance(deck) {
            true => {
                self.enter(deck, Some(from), now);
                Moved::Slide
            }
            false => Moved::End,
        }
    }

    /// Возвращает шаг назад: сначала анимацию, затем слайд целиком.
    pub fn back(&mut self, deck: &Presentation, now: f64) -> bool {
        if self.started.len() > 1 {
            self.started.pop();
            return true;
        }
        let is_moved = self.show.back(deck);
        if is_moved {
            self.enter(deck, None, now);
            self.finish(now);
            self.cues.clear();
        }
        is_moved
    }

    /// Переходит на другое место показа. `step` возвращает `false`, если
    /// такого места нет.
    pub fn turn(
        &mut self,
        deck: &Presentation,
        now: f64,
        step: impl FnOnce(&mut Show) -> bool,
    ) -> bool {
        let from = self.show.index();
        let is_moved = step(&mut self.show);
        if is_moved {
            self.enter(deck, Some(from), now);
        }
        is_moved
    }

    /// Показывает слайд презентации с этим номером, начиная с нуля.
    pub fn jump(&mut self, deck: &Presentation, index: usize, now: f64) -> bool {
        self.turn(deck, now, |show| show.to_slide(deck, index))
    }

    /// Все шаги слайда пройдены, переход окончен.
    fn finish(&mut self, now: f64) {
        self.entered = now - self.passage_length();
        self.started = vec![f64::NEG_INFINITY; self.schedule.steps.len()];
    }

    /// Щелчок по фигуре, которая запускает собственную анимацию.
    pub fn trigger(&mut self, shape: ShapeId, now: f64) -> bool {
        let known = self.schedule.triggers.iter();
        let Some((_, steps)) = known.clone().find(|(known, _)| *known == shape) else {
            return false;
        };
        let started = self.triggered.entry(shape).or_default();
        if started.len() >= steps.len() {
            // Повторный щелчок проигрывает анимацию заново.
            started.clear();
        }
        let step = steps.get(started.len()).cloned();
        started.push(now);
        let cues = self.recordings(step.as_ref(), now);
        self.cues.extend(cues);
        true
    }

    pub fn has_trigger(&self, shape: ShapeId) -> bool {
        let mut known = self.schedule.triggers.iter();
        known.any(|(known, _)| *known == shape)
    }

    /// Можно ли сменить слайд щелчком мыши.
    pub fn answers_clicks(&self) -> bool {
        let is_last = self.started.len() >= self.schedule.steps.len();
        !is_last || self.is_manual || self.transition.as_ref().is_none_or(|own| own.on_click)
    }

    /// Когда слайд сменится сам.
    pub fn leaves_at(&self) -> Option<f64> {
        let after = self.transition.as_ref()?.after?;
        if self.is_manual {
            return None;
        }
        if self.started.len() < self.schedule.steps.len() {
            return None;
        }
        let shown = self.entered + self.passage_length() + f64::from(after);
        Some(shown.max(self.settles_at()))
    }

    /// Когда показ продвинется сам: начнётся следующий шаг анимации или
    /// сменится слайд. Шаги без записанного времени делят время слайда поровну.
    pub fn moves_at(&self) -> Option<f64> {
        let begun = self.started.len();
        let count = self.schedule.steps.len();
        if begun >= count {
            return self.leaves_at();
        }
        let own = self.transition.as_ref().filter(|_| !self.is_manual)?;
        let after = f64::from(own.after?);
        let known = own.steps.get(begun - 1).copied().map(f64::from);
        let time = known.unwrap_or(after * begun as f64 / count as f64);
        Some(self.entered + self.passage_length() + time)
    }

    /// Когда закончится последний начатый шаг.
    pub fn settles_at(&self) -> f64 {
        let main = self.started.iter().zip(&self.schedule.steps);
        let own = self.triggered.iter().flat_map(|(shape, started)| {
            let mut known = self.schedule.triggers.iter();
            let steps = known.find(|(known, _)| known == shape);
            started
                .iter()
                .zip(steps.into_iter().flat_map(|(_, steps)| steps))
        });
        let ends = main.chain(own);
        ends.map(|(started, step)| started + f64::from(step.length))
            .fold(self.entered + self.passage_length(), f64::max)
    }

    /// Меняется ли сейчас картинка.
    pub fn is_moving(&self, now: f64) -> bool {
        if now < self.settles_at() {
            return true;
        }
        let main = self.started.iter().zip(&self.schedule.steps);
        let own = self.triggered.iter().flat_map(|(shape, started)| {
            let mut known = self.schedule.triggers.iter();
            let steps = known.find(|(known, _)| known == shape);
            started
                .iter()
                .zip(steps.into_iter().flat_map(|(_, steps)| steps))
        });
        let begun = main.chain(own).flat_map(|(_, step)| &step.effects);
        // Повторы без конца продолжаются до смены слайда.
        begun
            .filter_map(|(index, _)| self.effects.get(*index))
            .any(|effect| effect.length().is_none())
    }

    /// Переход к текущему слайду, пока он не закончился.
    pub fn passage(&self, now: f64) -> Option<Passage> {
        let kind = self.transition.as_ref()?.kind?;
        let length = self.passage_length();
        let passed = now - self.entered;
        if length <= 0.0 || passed >= length {
            return None;
        }
        Some(Passage {
            from: self.from,
            frame: frame(kind, passed / length, self.show.index()),
        })
    }

    /// Вид всех анимированных фигур слайда.
    pub fn looks(&self, deck: &Presentation, now: f64) -> HashMap<ShapeId, Look> {
        let mut output = HashMap::new();
        let Some(slide) = self.show.slide(deck) else {
            return output;
        };
        for shape in &slide.shapes {
            let own = self
                .effects
                .iter()
                .filter(|effect| effect.shape == shape.id);
            if own.clone().next().is_some() {
                output.insert(shape.id, self.start_look(deck, shape));
            }
        }
        let count = self.started.len();
        let main = self.started.iter().zip(&self.schedule.steps).enumerate();
        // Следующий шаг мгновенно завершает предыдущие.
        let main = main.map(|(at, (started, step))| (at + 1 < count, *started, step));
        let own = self.triggered.iter().flat_map(|(shape, started)| {
            let mut known = self.schedule.triggers.iter();
            let steps = known.find(|(known, _)| known == shape);
            let steps = steps.into_iter().flat_map(|(_, steps)| steps);
            let count = started.len();
            let begun = started.iter().zip(steps).enumerate();
            begun.map(move |(at, (started, step))| (at + 1 < count, *started, step))
        });
        let steps: Vec<(bool, f64, &Step)> = main.chain(own).collect();
        for (is_passed, started, step) in steps {
            for (index, begin) in &step.effects {
                let Some(effect) = self.effects.get(*index) else {
                    continue;
                };
                let time = now - started - f64::from(*begin);
                if time < 0.0 && !is_passed {
                    continue;
                }
                let is_endless = effect.length().is_none();
                let time = match is_passed && !is_endless {
                    true => f64::INFINITY,
                    false => time.max(0.0),
                };
                if let Some(look) = output.get_mut(&effect.shape) {
                    look.apply(effect, time);
                }
            }
        }
        output
    }

    /// Вид до первого эффекта: появляющееся ещё скрыто.
    fn start_look(&self, deck: &Presentation, shape: &Shape) -> Look {
        let base = place(deck, shape);
        let own = || {
            self.effects
                .iter()
                .filter(|effect| effect.shape == shape.id)
        };
        // Без первого появления фигура видна с самого начала.
        let first = |wanted: &dyn Fn(&Effect) -> bool| {
            let mut found = own().filter(|effect| wanted(effect));
            let first = found.find(|effect| effect.reveals() || effect.hides());
            State::new(base, first.is_none_or(|effect| !effect.reveals()))
        };
        let pieces = pieces(shape, &|| own().filter(|effect| effect.letters.is_some()));
        // Текст идёт по буквам отдельно, а фигура под ним — сразу целиком.
        let has_pieces = !pieces.is_empty();
        let is_split = |effect: &Effect| has_pieces && effect.letters.is_some();
        let is_background = |effect: &Effect| {
            effect.part == Part::Background || is_split(effect) && effect.part == Part::Whole
        };
        let is_ranged = |effect: &Effect, index: u32| {
            matches!(effect.part, Part::Paragraphs(..)) && effect.covers(index) && !is_split(effect)
        };
        let count = shape.text.as_ref().map_or(0, Vec::len) as u32;
        let paragraphs = (0..count)
            .filter(|index| own().any(|effect| is_ranged(effect, *index)))
            .map(|index| (index, first(&|effect| is_ranged(effect, index))));
        let paragraphs = paragraphs.collect();
        let pieces = pieces.into_iter().map(|(index, pieces)| {
            let state = first(&|effect| is_split(effect) && effect.covers(index));
            let pieces = pieces.into_iter().map(|(range, letter, word)| Piece {
                range,
                letter,
                word,
                state: state.clone(),
            });
            (index, pieces.collect())
        });
        Look {
            whole: first(&|effect| effect.part == Part::Whole && !is_split(effect)),
            background: own().any(is_background).then(|| first(&is_background)),
            paragraphs,
            pieces: pieces.collect(),
        }
    }
}

/// Границы части в абзаце, её номер среди букв и среди слов.
type Bounds = (Range<usize>, usize, usize);

/// Части текста, которые показываются по очереди. Если один эффект идёт по
/// буквам, а другой по словам, текст делится на буквы.
fn pieces<'a, I: Iterator<Item = &'a Effect>>(
    shape: &Shape,
    lettered: &dyn Fn() -> I,
) -> BTreeMap<u32, Vec<Bounds>> {
    let by_letter = lettered().any(|effect| {
        effect
            .letters
            .is_some_and(|letters| letters.unit == TextUnit::Letter)
    });
    let unit = match by_letter {
        true => TextUnit::Letter,
        false => TextUnit::Word,
    };
    let mut output = BTreeMap::new();
    let (mut letters, mut words) = (0, 0);
    for (line, index) in shape.text.iter().flatten().zip(0_u32..) {
        if !lettered().any(|effect| effect.covers(index)) {
            continue;
        }
        let text = line.text();
        let whole = TextUnit::Word.split(&text);
        let own = unit
            .split(&text)
            .into_iter()
            .enumerate()
            .map(|(at, range)| {
                let word = whole.partition_point(|word| word.end <= range.start);
                (range, letters + at, words + word)
            });
        let own: Vec<Bounds> = own.collect();
        letters += own.len();
        words += whole.len();
        if !own.is_empty() {
            output.insert(index, own);
        }
    }
    output
}

impl Look {
    /// `time` отсчитывается от начала эффекта. Отрицательное — он ещё не идёт.
    fn apply(&mut self, effect: &Effect, time: f64) {
        let on = |state: &mut State, time: f64| {
            let base = state.base;
            state.apply(effect, &base, time);
        };
        let letters = effect.letters.filter(|_| !self.pieces.is_empty());
        if let Some(letters) = letters.filter(|_| effect.part != Part::Background) {
            let own = self.pieces.iter_mut();
            let own = own.filter(|(index, _)| effect.covers(**index));
            let own: Vec<&mut Piece> = own.flat_map(|(_, pieces)| pieces).collect();
            let place = |piece: &Piece| match letters.unit {
                TextUnit::Letter => piece.letter,
                TextUnit::Word => piece.word,
            };
            let first = own.first().map_or(0, |piece| place(piece));
            let last = own.last().map_or(0, |piece| place(piece));
            let wait = letters.wait(effect.duration());
            for piece in own {
                let at = match letters.is_backward {
                    true => last - place(piece),
                    false => place(piece) - first,
                };
                let time = time - wait * at as f64;
                if time >= 0.0 {
                    on(&mut piece.state, time);
                }
            }
        }
        match effect.part {
            Part::Whole if letters.is_none() => on(&mut self.whole, time),
            Part::Whole | Part::Background => {
                if let Some(state) = &mut self.background {
                    on(state, time);
                }
            }
            Part::Paragraphs(..) if letters.is_none() => {
                for (index, state) in &mut self.paragraphs {
                    if effect.covers(*index) {
                        on(state, time);
                    }
                }
            }
            Part::Paragraphs(..) => {}
        }
    }
}

/// Вид слайда после всей его анимации.
pub fn settled(deck: &Presentation, index: usize) -> HashMap<ShapeId, Look> {
    let Some(show) = Show::start(deck, index) else {
        return HashMap::new();
    };
    let mut player = Player::new(deck, show, 0.0);
    player.finish(0.0);
    player.looks(deck, 0.0)
}

fn place(deck: &Presentation, shape: &Shape) -> Place {
    let frame = &shape.frame;
    let share = |value: f64, whole: i64| value / whole.max(1) as f64;
    Place {
        x: share(frame.x as f64 + frame.width as f64 / 2.0, deck.width),
        y: share(frame.y as f64 + frame.height as f64 / 2.0, deck.height),
        width: share(frame.width as f64, deck.width),
        height: share(frame.height as f64, deck.height),
    }
}
