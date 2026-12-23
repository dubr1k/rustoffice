//! Связь макроса с окном. Макрос идёт в своём потоке и ждёт ответа на каждое
//! сообщение, окно показывает вопросы и может его остановить.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use egui::Context;
use ro_automation::{Deed, Desk, InputBox, MessageBox, Paused, Reached, Shown};
use ro_documents::spreadsheet_now;

/// Больше строк вывода окно не хранит: макрос может печатать в цикле.
const MAX_LINES: usize = 1_000;
const MAX_LINE: usize = 2_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ask {
    Message(MessageBox),
    Input(InputBox),
    /// Макрос остановлен отладчиком.
    Paused(Arc<Paused>),
}

/// Докуда идти после остановки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Go {
    /// До точки останова.
    #[default]
    Run,
    /// До следующей строки, в том числе в вызванной процедуре.
    Into,
    /// До следующей строки этой процедуры.
    Over,
    /// До возврата из этой процедуры.
    Out,
}

/// `vbCancel`: так отвечает и остановленный макрос.
pub(super) const CANCEL: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Reply {
    Button(i32),
    Text(Option<String>),
    Go(Go),
    /// Действие в открытой форме.
    Deed(Deed),
}

#[derive(Default)]
struct Board {
    ask: Option<Ask>,
    /// Открытые формы.
    forms: Option<Arc<Shown>>,
    printed: Vec<String>,
    /// Сколько строк пропущено в начале.
    dropped: usize,
    /// Точки останова: модуль и строка.
    marks: Vec<(String, usize)>,
}

/// Сторона окна. Если её бросить, макрос останавливается.
pub(super) struct Line {
    board: Arc<Mutex<Board>>,
    replies: Sender<Reply>,
    stop: Arc<AtomicBool>,
    /// Растёт, когда меняются точки останова.
    turn: Arc<AtomicU64>,
}

/// Сторона макроса.
pub(super) struct WindowDesk {
    board: Arc<Mutex<Board>>,
    replies: Receiver<Reply>,
    /// Действия в формах, до которых код ещё не дошёл.
    deeds: VecDeque<Deed>,
    ctx: Context,
    offset_minutes: i32,
    turn: Arc<AtomicU64>,
    /// Своя копия точек: замок на каждой строке замедлил бы макрос.
    marks: HashMap<String, Vec<usize>>,
    known: u64,
    go: Go,
    /// Глубина вызовов при последней остановке.
    depth: usize,
    /// Глубина строки, до которой макрос дошёл.
    reached: usize,
    /// Макрос отлаживают, а не просто выполняют.
    is_watched: bool,
}

/// Как начинается макрос: сразу по шагам или до точки останова.
pub(super) fn connect(
    ctx: &Context,
    offset_minutes: i32,
    go: Go,
    marks: Vec<(String, usize)>,
) -> (Line, WindowDesk) {
    let is_watched = go != Go::Run || !marks.is_empty();
    let board = Arc::new(Mutex::new(Board {
        marks,
        ..Board::default()
    }));
    let turn = Arc::new(AtomicU64::new(1));
    let (sender, replies) = channel();
    let line = Line {
        board: Arc::clone(&board),
        replies: sender,
        stop: Arc::default(),
        turn: Arc::clone(&turn),
    };
    let desk = WindowDesk {
        board,
        replies,
        deeds: VecDeque::new(),
        ctx: ctx.clone(),
        offset_minutes,
        turn,
        marks: HashMap::new(),
        known: 0,
        go,
        depth: 0,
        reached: 0,
        is_watched,
    };
    (line, desk)
}

impl Line {
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    pub fn ask(&self) -> Option<Ask> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.ask.clone()
    }

    pub fn reply(&self, reply: Reply) {
        let mut board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.ask = None;
        // Макрос мог уже закончиться.
        let _ = self.replies.send(reply);
    }

    pub fn forms(&self) -> Option<Arc<Shown>> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.forms.clone()
    }

    /// Отдаёт действия в формах. На вопрос макроса они не отвечают.
    pub fn send(&self, deeds: Vec<Deed>) {
        for deed in deeds {
            let _ = self.replies.send(Reply::Deed(deed));
        }
    }

    /// Просит остановиться. Открытое окно макроса закрывается отказом.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.reply(Reply::Button(CANCEL));
    }

    pub fn set_marks(&self, marks: Vec<(String, usize)>) {
        let mut board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.marks = marks;
        drop(board);
        self.turn.fetch_add(1, Ordering::Release);
    }

    pub fn is_stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Напечатанное и число пропущенных строк.
    pub fn printed(&self) -> (Vec<String>, usize) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        (board.printed.clone(), board.dropped)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl WindowDesk {
    fn wait(&mut self, ask: Ask) -> Option<Reply> {
        {
            let mut board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
            // Ответ, который опоздал к прежнему вопросу, новому не достаётся.
            while let Ok(own) = self.replies.try_recv() {
                if let Reply::Deed(own) = own {
                    self.deeds.push_back(own);
                }
            }
            board.ask = Some(ask);
        }
        self.ctx.request_repaint();
        loop {
            match self.replies.recv().ok()? {
                Reply::Deed(own) => self.deeds.push_back(own),
                own => return Some(own),
            }
        }
    }

    fn refresh(&mut self) {
        let turn = self.turn.load(Ordering::Acquire);
        if turn == self.known {
            return;
        }
        self.known = turn;
        self.marks.clear();
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        for (module, line) in &board.marks {
            let own = self.marks.entry(module.clone()).or_default();
            own.push(*line);
        }
    }
}

impl Desk for WindowDesk {
    fn message(&mut self, message: &MessageBox) -> i32 {
        match self.wait(Ask::Message(message.clone())) {
            Some(Reply::Button(own)) => own,
            _ => CANCEL,
        }
    }

    fn input(&mut self, input: &InputBox) -> Option<String> {
        match self.wait(Ask::Input(input.clone())) {
            Some(Reply::Text(own)) => own,
            _ => None,
        }
    }

    fn show_forms(&mut self, forms: Arc<Shown>) {
        let mut board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.forms = Some(forms).filter(|own| !own.panes.is_empty());
        drop(board);
        self.ctx.request_repaint();
    }

    fn attend(&mut self, waits: bool) -> Option<Deed> {
        if let Some(own) = self.deeds.pop_front() {
            return Some(own);
        }
        let reply = match waits {
            true => self.replies.recv().ok(),
            false => self.replies.try_recv().ok(),
        };
        // Другой ответ без вопроса — это просьба остановиться.
        match reply? {
            Reply::Deed(own) => Some(own),
            _ => None,
        }
    }

    fn print(&mut self, line: &str) {
        let mut board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        if board.printed.len() >= MAX_LINES {
            // Половина уходит сразу, чтобы не сдвигать список на каждой строке.
            board.printed.drain(..MAX_LINES / 2);
            board.dropped += MAX_LINES / 2;
        }
        board.printed.push(line.chars().take(MAX_LINE).collect());
    }

    fn now(&mut self) -> f64 {
        spreadsheet_now(self.offset_minutes)
    }

    fn reached(&mut self, place: &Reached<'_>) -> bool {
        self.refresh();
        self.reached = place.depth;
        let is_marked = !self.marks.is_empty()
            && self
                .marks
                .get(place.module)
                .is_some_and(|own| own.contains(&place.line));
        is_marked
            || place.is_stop
            || match self.go {
                Go::Run => false,
                Go::Into => true,
                Go::Over => place.depth <= self.depth,
                Go::Out => place.depth < self.depth,
            }
    }

    fn catches(&self) -> bool {
        self.is_watched
    }

    fn pause(&mut self, view: &Paused) {
        self.is_watched = true;
        self.depth = self.reached;
        self.go = match self.wait(Ask::Paused(Arc::new(view.clone()))) {
            Some(Reply::Go(own)) => own,
            _ => Go::Run,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message() -> MessageBox {
        MessageBox {
            text: "Да?".into(),
            title: None,
            style: 4,
        }
    }

    #[test]
    fn macro_waits_for_the_window() {
        let (line, mut desk) = connect(&Context::default(), 0, Go::Run, Vec::new());
        let work = std::thread::spawn(move || desk.message(&message()));
        while line.ask().is_none() {
            std::thread::yield_now();
        }
        line.reply(Reply::Button(6));
        assert_eq!(work.join().unwrap(), 6);
        assert_eq!(line.ask(), None);
    }

    #[test]
    fn closed_window_stops_the_macro() {
        let (line, mut desk) = connect(&Context::default(), 0, Go::Run, Vec::new());
        let flag = line.stop_flag();
        drop(line);
        assert!(flag.load(Ordering::Relaxed));
        assert_eq!(desk.message(&message()), CANCEL);
    }

    #[test]
    fn output_keeps_the_last_lines() {
        let (line, mut desk) = connect(&Context::default(), 0, Go::Run, Vec::new());
        for number in 0..MAX_LINES + 1 {
            desk.print(&number.to_string());
        }
        let (printed, dropped) = line.printed();
        assert_eq!(printed.len() + dropped, MAX_LINES + 1);
        assert_eq!(printed.last().map(String::as_str), Some("1000"));
    }

    #[test]
    fn steps_and_marks_choose_the_line() {
        let marks = vec![("Main".to_owned(), 5)];
        let (line, mut desk) = connect(&Context::default(), 0, Go::Into, marks);
        let at = |line, depth| Reached {
            module: "Main",
            line,
            depth,
            is_stop: false,
        };
        assert!(desk.reached(&at(2, 1)) && desk.catches());
        (desk.go, desk.depth) = (Go::Over, 1);
        assert!(!desk.reached(&at(9, 2)) && desk.reached(&at(3, 1)));
        desk.go = Go::Out;
        assert!(!desk.reached(&at(4, 1)) && desk.reached(&at(5, 1)));
        // Новые точки видны работающему макросу.
        desk.go = Go::Run;
        line.set_marks(Vec::new());
        assert!(!desk.reached(&at(5, 1)));
    }
}
