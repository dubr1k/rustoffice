//! Диаграмма последовательности.

use super::MAX_PARTS;
use super::label::clean;
use crate::{Block, End, Message, Note, NoteSide, Sequence, Step};

/// Стрелки сообщений: запись, пунктир, начало и конец. Длинные идут раньше.
const ARROWS: [(&str, bool, End, End); 10] = [
    ("<<-->>", true, End::Arrow, End::Arrow),
    ("<<->>", false, End::Arrow, End::Arrow),
    ("-->>", true, End::None, End::Arrow),
    ("->>", false, End::None, End::Arrow),
    ("--x", true, End::None, End::Cross),
    ("-x", false, End::None, End::Cross),
    ("--)", true, End::None, End::Open),
    ("-)", false, End::None, End::Open),
    ("-->", true, End::None, End::None),
    ("->", false, End::None, End::None),
];

#[derive(Default)]
struct Draft {
    sequence: Sequence,
    /// Имена участников в том же порядке, что и подписи.
    names: Vec<String>,
    /// Открытые рамки. `false` — рамка участников или фона, она не рисуется.
    open: Vec<bool>,
    /// Номер следующего сообщения, если они нумеруются.
    number: Option<usize>,
}

pub fn parse(lines: &[String]) -> Option<Sequence> {
    let mut draft = Draft::default();
    for line in lines {
        draft.line(line.trim_end_matches(';').trim())?;
    }
    let parts = draft.sequence.steps.len().max(draft.names.len());
    let is_whole = draft.open.is_empty() && !draft.names.is_empty() && parts <= MAX_PARTS;
    is_whole.then_some(draft.sequence)
}

impl Draft {
    fn person(&mut self, name: &str) -> usize {
        let name = name.trim();
        if let Some(at) = self.names.iter().position(|known| known == name) {
            return at;
        }
        self.names.push(name.to_owned());
        self.sequence.people.push((clean(name), false));
        self.names.len() - 1
    }

    fn line(&mut self, line: &str) -> Option<()> {
        let word = line.split_whitespace().next().unwrap_or_default();
        let rest = line[word.len()..].trim();
        let steps = &mut self.sequence.steps;
        match word {
            "" | "activate" | "deactivate" | "destroy" | "link" | "links" | "accTitle:"
            | "accDescr:" => {}
            "title" | "title:" => self.sequence.title = clean(rest.trim_start_matches(':')),
            "autonumber" => {
                let first = rest.split_whitespace().next();
                self.number = match first {
                    Some("off") => None,
                    first => Some(first.map_or(Some(1), |first| first.parse().ok())?),
                };
            }
            "participant" | "actor" => self.introduce(rest, word == "actor"),
            "create" => {
                let (kind, rest) = rest.split_once(' ')?;
                self.introduce(rest.trim(), kind == "actor");
            }
            "box" | "rect" => self.open.push(false),
            "loop" | "alt" | "opt" | "par" | "critical" | "break" => {
                self.open.push(true);
                steps.push(Step::Open(Block {
                    kind: word.to_owned(),
                    title: clean(rest),
                }));
            }
            "else" | "and" | "option" => {
                (*self.open.last()?).then(|| steps.push(Step::Next(clean(rest))))?;
            }
            "end" => {
                if self.open.pop()? {
                    steps.push(Step::Close);
                }
            }
            "Note" | "note" => self.note(rest)?,
            _ => self.message(line)?,
        }
        Some(())
    }

    fn introduce(&mut self, rest: &str, is_actor: bool) {
        let (name, label) = rest.split_once(" as ").unwrap_or((rest, rest));
        let at = self.person(name);
        self.sequence.people[at] = (clean(label), is_actor);
    }

    fn note(&mut self, rest: &str) -> Option<()> {
        let (place, text) = rest.split_once(':')?;
        let sides = [
            ("left of ", NoteSide::Left),
            ("right of ", NoteSide::Right),
            ("over ", NoteSide::Over),
        ];
        let mut sides = sides.into_iter();
        let (names, side) =
            sides.find_map(|(mark, side)| Some((place.strip_prefix(mark)?, side)))?;
        let (from, to) = names.split_once(',').unwrap_or((names, names));
        let (from, to) = (self.person(from), self.person(to));
        self.sequence.steps.push(Step::Note(Note {
            side,
            from: from.min(to),
            to: from.max(to),
            text: clean(text),
        }));
        Some(())
    }

    fn message(&mut self, line: &str) -> Option<()> {
        let (way, text) = line.split_once(':').unwrap_or((line, ""));
        // Раньше всех стоит настоящая стрелка: в имени может быть черта.
        let found = ARROWS
            .iter()
            .filter_map(|arrow| Some((way.find(arrow.0)?, arrow)));
        let (at, (mark, is_dotted, tail, head)) =
            found.min_by_key(|(at, arrow)| (*at, usize::MAX - arrow.0.len()))?;
        // Знаки `+` и `-` показывают, что участник занят. Полосы занятости не
        // рисуются.
        let to = way[at + mark.len()..].trim_start_matches(['+', '-']);
        if way[..at].trim().is_empty() || to.trim().is_empty() {
            return None;
        }
        let (from, to) = (self.person(&way[..at]), self.person(to));
        let mut text = clean(text);
        if let Some(number) = &mut self.number {
            text = format!("{number}. {text}");
            *number = number.saturating_add(1);
        }
        self.sequence.steps.push(Step::Message(Message {
            from,
            to,
            text,
            is_dotted: *is_dotted,
            tail: *tail,
            head: *head,
        }));
        Some(())
    }
}
