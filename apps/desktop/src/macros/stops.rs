//! Точки останова. В файл они не попадают, как и в Office.

use std::collections::BTreeSet;

use ro_shell::TabId;

#[derive(Default)]
pub(super) struct Stops(Vec<(TabId, String, usize)>);

impl Stops {
    /// Строки модуля с точками.
    pub fn of(&self, tab: TabId, module: &str) -> Vec<usize> {
        let own = self.0.iter();
        let own = own.filter(|(id, name, _)| *id == tab && name == module);
        own.map(|(.., line)| *line).collect()
    }

    /// Все точки документа: модуль и строка.
    pub fn all(&self, tab: TabId) -> Vec<(String, usize)> {
        let own = self.0.iter().filter(|(id, ..)| *id == tab);
        own.map(|(_, name, line)| (name.clone(), *line)).collect()
    }

    /// Ставит или убирает точку. На строке без команд остановиться нельзя,
    /// тогда точка встаёт на ближайшую ниже.
    pub fn toggle(
        &mut self,
        tab: TabId,
        module: &str,
        line: usize,
        lines: Option<&BTreeSet<usize>>,
    ) {
        let line = match lines.filter(|own| !own.is_empty()) {
            Some(own) => match own.range(line..).next() {
                Some(own) => *own,
                None => return,
            },
            None => line,
        };
        let own = (tab, module.to_owned(), line);
        match self.0.iter().position(|known| *known == own) {
            Some(at) => drop(self.0.remove(at)),
            None => self.0.push(own),
        }
    }

    /// Точки остаются на своих строках, когда код вокруг меняется.
    pub fn follow(&mut self, tab: TabId, module: &str, before: &str, after: &str) {
        let is_own = |own: &(TabId, String, usize)| own.0 == tab && own.1 == module;
        if !self.0.iter().any(is_own) {
            return;
        }
        let (old, new): (Vec<_>, Vec<_>) = (before.lines().collect(), after.lines().collect());
        let pairs = old.iter().zip(&new);
        let head = pairs.take_while(|(one, other)| one == other).count();
        let rest = old.len().min(new.len()) - head;
        let pairs = old.iter().rev().zip(new.iter().rev()).take(rest);
        let tail = pairs.take_while(|(one, other)| one == other).count();
        self.0.retain_mut(|own| {
            if !is_own(own) || own.2 <= head {
                return true;
            }
            if own.2 > old.len() - tail {
                own.2 = own.2 + new.len() - old.len();
                return true;
            }
            // Строку изменили: точка держится, пока строк не стало меньше.
            own.2 <= new.len() - tail
        });
        self.0.sort_unstable();
        self.0.dedup();
    }

    pub fn rename(&mut self, tab: TabId, module: &str, name: &str) {
        for own in &mut self.0 {
            if own.0 == tab && own.1 == module {
                own.1 = name.to_owned();
            }
        }
    }

    pub fn drop_module(&mut self, tab: TabId, module: &str) {
        self.0.retain(|own| own.0 != tab || own.1 != module);
    }

    pub fn forget(&mut self, tab: TabId) {
        self.0.retain(|own| own.0 != tab);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab() -> TabId {
        let document = ro_documents::OpenDocument::blank(
            ro_documents::DocumentKind::Writer,
            &ro_documents::OpenOptions::default(),
        );
        ro_shell::Window::new(ro_i18n::Language::Russian).open("a", None, document.unwrap())
    }

    #[test]
    fn marks_stand_only_on_code() {
        let (tab, mut stops) = (tab(), Stops::default());
        let lines = BTreeSet::from([2, 5]);
        stops.toggle(tab, "A", 3, Some(&lines));
        assert_eq!(stops.of(tab, "A"), [5]);
        stops.toggle(tab, "A", 5, Some(&lines));
        stops.toggle(tab, "A", 6, Some(&lines));
        assert!(stops.all(tab).is_empty());
    }

    #[test]
    fn marks_follow_the_code() {
        let (tab, mut stops) = (tab(), Stops::default());
        for line in [1, 2, 4] {
            stops.toggle(tab, "A", line, None);
        }
        stops.follow(tab, "A", "a\nb\nc\nd", "a\nx\nb\nc\nd");
        assert_eq!(stops.of(tab, "A"), [1, 3, 5]);
        // Строка с точкой исчезла вместе с ней.
        stops.follow(tab, "A", "a\nx\nb\nc\nd", "a\nx\nc\nd");
        assert_eq!(stops.of(tab, "A"), [1, 4]);
    }
}
