//! Остановки между строками и снимок переменных.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ro_basic::value::{Foreign, Value};
use ro_basic::{
    Fault, Given, Host, InputBox, Limits, Locale, Machine, MessageBox, Paused, Program, Reached,
    Source, SourceKind,
};
use ro_i18n::Language;

/// Останавливается на названных строках и всё записывает.
#[derive(Default)]
struct Watcher {
    stops: Vec<usize>,
    lines: Vec<usize>,
    views: Vec<Paused>,
}

impl Host for Watcher {
    fn locale(&self) -> Locale {
        Locale {
            language: Language::English,
        }
    }

    fn global(&mut self, _: &str, _: &[Given]) -> Result<Option<Value>, Fault> {
        Ok(None)
    }

    fn module(&mut self, _: &str) -> Option<Value> {
        None
    }

    fn call(&mut self, _: &Rc<dyn Foreign>, _: &str, _: &[Given]) -> Result<Value, Fault> {
        Err(Fault::MEMBER)
    }

    fn set(&mut self, _: &Rc<dyn Foreign>, _: &str, _: &[Given], _: Value) -> Result<(), Fault> {
        Err(Fault::MEMBER)
    }

    fn items(&mut self, _: &Rc<dyn Foreign>) -> Result<Vec<Value>, Fault> {
        Err(Fault::MEMBER)
    }

    fn bracket(&mut self, _: &str) -> Result<Value, Fault> {
        Err(Fault::MEMBER)
    }

    fn create(&mut self, _: &str) -> Option<Value> {
        None
    }

    fn message(&mut self, _: &MessageBox) -> i32 {
        1
    }

    fn input(&mut self, _: &InputBox) -> Option<String> {
        None
    }

    fn print(&mut self, _: &str) {}

    fn now(&mut self) -> f64 {
        0.0
    }

    fn waited(&self) -> Duration {
        Duration::ZERO
    }

    fn reached(&mut self, place: &Reached<'_>) -> bool {
        self.lines.push(place.line);
        place.is_stop || self.stops.contains(&place.line)
    }

    fn catches(&self) -> bool {
        true
    }

    fn pause(&mut self, view: &Paused) {
        self.views.push(view.clone());
    }
}

fn run(code: &str, stops: &[usize]) -> Watcher {
    let source = Source {
        name: "Main".into(),
        kind: SourceKind::Standard,
        text: code.into(),
    };
    let program = Program::new(&[source], "").unwrap();
    let mut host = Watcher {
        stops: stops.to_vec(),
        ..Watcher::default()
    };
    let limits = Limits::default();
    let stop = Arc::new(AtomicBool::new(false));
    let mut machine = Machine::new(Rc::new(program), &mut host, limits, stop).unwrap();
    let _ = machine.call("Main", "Start", Vec::new());
    drop(machine);
    host
}

#[test]
fn every_line_is_reached_in_order() {
    let code = "Sub Start()\nFor i = 1 To 2\nx = i\nNext\nEnd Sub";
    assert_eq!(run(code, &[]).lines, [2, 3, 4, 3, 4, 5]);
    assert_eq!(
        Program::lines(code, "")
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [2, 3, 4, 5]
    );
}

#[test]
fn snapshot_shows_calls_and_values() {
    let code = "Dim total As Long\n\
        Sub Start()\n\
        Dim items(1 To 2) As String\n\
        items(2) = \"b\"\n\
        total = 5\n\
        Inner 7\n\
        End Sub\n\
        Sub Inner(ByVal n As Integer)\n\
        Stop\n\
        End Sub";
    let host = run(code, &[]);
    let [view] = &host.views[..] else {
        panic!("одна остановка");
    };
    assert_eq!(view.fault, None);
    let [inner, start] = &view.calls[..] else {
        panic!("два вызова");
    };
    assert_eq!((inner.place.line, start.place.line), (9, 6));
    let n = &inner.variables[0];
    assert_eq!((&*n.name, &*n.kind, &*n.value), ("n", "Integer", "7"));
    assert_eq!(inner.shared[0].value, "5");
    let items = &start.variables[0];
    assert_eq!(items.value, "(1 To 2)");
    assert_eq!(
        (&*items.parts[1].name, &*items.parts[1].value),
        ("(2)", "\"b\"")
    );
}

#[test]
fn only_unhandled_errors_stop() {
    let caught = "Sub Start()\nOn Error Resume Next\nx = 1 / 0\nEnd Sub";
    assert!(run(caught, &[]).views.is_empty());
    let host = run(
        "Sub Start()\nInner\nEnd Sub\nSub Inner()\nx = 1 / 0\nEnd Sub",
        &[],
    );
    assert_eq!(host.views.len(), 1);
    assert!(host.views[0].fault.is_some());
    assert_eq!(host.views[0].calls[0].place.line, 5);
}

#[test]
fn false_assertion_stops() {
    let host = run(
        "Sub Start()\nDebug.Assert 1 = 1\nDebug.Assert 1 = 2\nEnd Sub",
        &[],
    );
    assert_eq!(host.views.len(), 1);
    assert_eq!(host.views[0].calls[0].place.line, 3);
}
