//! Кто участвует в работе: имена и последние движения.

use std::collections::BTreeMap;

use ro_coediting::{MAX_NAME, Participant};
use ro_session::Lane;
use ro_view_kit::{People, Person, person_color};

/// Чаще этого места не рассылаются, секунд. Рука движется плавно и так.
pub const PAUSE: f64 = 0.1;

/// Имя прислала чужая программа: без переносов и не длиннее предела.
pub fn tidy(name: &str) -> String {
    let name = name.chars().filter(|sign| !sign.is_control());
    let name: String = name.take(MAX_NAME).collect();
    match name.trim() {
        "" => "?".to_owned(),
        name => name.to_owned(),
    }
}

struct Member {
    name: String,
    is_here: bool,
    moved: f64,
}

/// Помнит и тех, кто вышел: их имена нужны журналу.
#[derive(Default)]
pub struct Roster {
    all: BTreeMap<Lane, Member>,
}

impl Roster {
    /// Возвращает, изменился ли список.
    pub fn set(&mut self, lane: Lane, name: &str, is_here: bool) -> bool {
        if let Some(own) = self.all.get(&lane)
            && own.is_here == is_here
            && own.name == name
        {
            return false;
        }
        let moved = self.all.get(&lane).map_or(f64::MIN, |own| own.moved);
        let member = Member {
            name: name.to_owned(),
            is_here,
            moved,
        };
        self.all.insert(lane, member);
        true
    }

    /// Участник только что сменил место.
    pub fn moved(&mut self, lane: Lane, now: f64) {
        if let Some(own) = self.all.get_mut(&lane) {
            own.moved = now;
        }
    }

    pub fn list(&self) -> Vec<Participant> {
        let all = self.all.iter().map(|(lane, own)| Participant {
            lane: lane.number(),
            name: own.name.clone(),
            is_here: own.is_here,
        });
        all.collect()
    }

    pub fn names(&self) -> BTreeMap<Lane, String> {
        let all = self.all.iter();
        all.map(|(lane, own)| (*lane, own.name.clone())).collect()
    }

    /// Кто сейчас на связи.
    pub fn here(&self) -> impl Iterator<Item = (Lane, &str)> {
        let here = self.all.iter().filter(|(_, own)| own.is_here);
        here.map(|(lane, own)| (*lane, own.name.as_str()))
    }

    /// Участники для вида документа.
    pub fn people(&self) -> People {
        let mut output = People::default();
        for (lane, own) in &self.all {
            let person = Person {
                name: own.name.clone(),
                color: person_color(*lane),
                moved: own.moved,
            };
            output.insert(*lane, person);
        }
        output
    }
}
