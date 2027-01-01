//! Действия пользователя в каждом редакторе.

use std::time::Duration;

use egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, pos2,
    vec2,
};
use ro_documents::DocumentKind;

/// Действий каждого вида в одном прогоне.
pub const ACTIONS: usize = 100;
/// Ввод виден не позже второго кадра: в первом правка применяется, панели
/// обновляются в следующем. Измеряется верхняя граница.
const SETTLED: u32 = 2;
/// Место внутри документа при окне 1280 × 820.
pub(crate) const CENTER: Pos2 = pos2(560.0, 430.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Probe {
    Input(DocumentKind),
    Scroll(DocumentKind),
    Switch,
    Paced(DocumentKind),
    Pinch(DocumentKind),
}

pub enum Step {
    /// Ждать, пока откроется столько вкладок.
    Open(usize),
    /// Перейти к вкладке с документом этого вида.
    Find(DocumentKind),
    /// События одного кадра и сколько кадров до результата.
    Act(Option<Probe>, Vec<Event>, u32),
    /// Подождать, пока закончится начатая работа.
    Settle(Duration),
    /// Ничего не делать: окно не должно тратить время.
    Rest(Duration),
    /// Запомнить число правок перед измерением и после него.
    Count(DocumentKind),
    Motion(DocumentKind),
    Pinch(DocumentKind),
}

pub fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    let event = |pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    vec![event(true), event(false)]
}

fn button(at: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

pub fn next_tab() -> Vec<Event> {
    key(Key::Tab, Modifiers::COMMAND)
}

pub(crate) fn wheel(distance: f32) -> Vec<Event> {
    vec![
        Event::PointerMoved(CENTER),
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, distance),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ]
}

/// Сотня одинаковых действий. Каждое событие — отдельный замер.
fn inputs(kind: DocumentKind) -> Vec<Vec<Event>> {
    let letter = |text: &str| vec![Event::Text(text.to_owned())];
    let plain = |pressed| key(pressed, Modifiers::NONE);
    let all = (0..ACTIONS).map(|index| match (kind, index % 2) {
        // Число и Enter: второе событие пересчитывает книгу.
        (DocumentKind::Sheets, 0) => letter("7"),
        (DocumentKind::Sheets, _) => plain(Key::Enter),
        // Выделенная фигура сдвигается стрелками.
        (DocumentKind::Slides, 0) => plain(Key::ArrowRight),
        (DocumentKind::Slides, _) => plain(Key::ArrowLeft),
        // Указатель тянет границу выделенной области.
        (DocumentKind::Pdf, _) => {
            let step = index as f32;
            vec![Event::PointerMoved(CENTER + vec2(step, step))]
        }
        _ => letter("а"),
    });
    all.collect()
}

/// Измерение одного редактора. Его вкладка уже показана.
fn exercise(kind: DocumentKind) -> Vec<Step> {
    let quiet = |events| Step::Act(None, events, SETTLED);
    let is_dragged = kind == DocumentKind::Pdf;
    let mut output = vec![
        Step::Find(kind),
        // Плавная прокрутка прошлой вкладки успевает остановиться.
        Step::Settle(Duration::from_secs(1)),
        quiet(vec![Event::PointerMoved(CENTER), button(CENTER, true)]),
    ];
    if !is_dragged {
        output.push(quiet(vec![button(CENTER, false)]));
    }
    output.push(Step::Count(kind));
    let inputs = inputs(kind).into_iter();
    output.extend(inputs.map(|events| Step::Act(Some(Probe::Input(kind)), events, SETTLED)));
    output.push(Step::Count(kind));
    if is_dragged {
        output.push(quiet(vec![button(CENTER, false)]));
    }
    let scroll = (0..ACTIONS).map(|index| if index < ACTIONS * 3 / 4 { -90.0 } else { 90.0 });
    output.extend(scroll.map(|by| Step::Act(Some(Probe::Scroll(kind)), wheel(by), 1)));
    output.push(Step::Motion(kind));
    output.push(Step::Pinch(kind));
    output
}

pub fn scenario(kinds: &[DocumentKind]) -> Vec<Step> {
    let mut output = vec![Step::Open(kinds.len())];
    // Прогрев: каждая вкладка показана хотя бы раз.
    output.extend(kinds.iter().map(|_| Step::Act(None, next_tab(), 5)));
    output.push(Step::Settle(Duration::from_secs(5)));
    output.push(Step::Rest(Duration::from_secs(5)));
    output.extend(kinds.iter().flat_map(|kind| exercise(*kind)));
    if kinds.len() > 1 {
        let switches = (0..ACTIONS).map(|_| next_tab());
        output.extend(switches.map(|events| Step::Act(Some(Probe::Switch), events, SETTLED)));
    }
    output
}
