//! Исполнение кода с поддельным хозяином. Он знает только одну ячейку.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ro_basic::value::{Foreign, Value};
use ro_basic::{
    Break, Failure, Fault, Given, Host, InputBox, Limits, Locale, Machine, MessageBox, Program,
    Source, SourceKind,
};
use ro_i18n::Language;

#[derive(Debug)]
struct Cell(String);

impl Foreign for Cell {
    fn class(&self) -> &str {
        "Range"
    }

    fn is_same(&self, _: &dyn Foreign) -> bool {
        false
    }
}

#[derive(Default)]
struct Sheet {
    cells: RefCell<HashMap<String, Value>>,
    lines: Vec<String>,
}

impl Sheet {
    fn address(object: &Rc<dyn Foreign>) -> String {
        let own: &dyn std::any::Any = &**object;
        own.downcast_ref::<Cell>().unwrap().0.clone()
    }
}

impl Host for Sheet {
    fn locale(&self) -> Locale {
        Locale {
            language: Language::English,
        }
    }

    fn global(&mut self, name: &str, given: &[Given]) -> Result<Option<Value>, Fault> {
        let [own] = given else {
            return Ok(None);
        };
        let address = own.value.to_text(self.locale())?;
        Ok((name == "range").then(|| Value::object(Cell(address.to_string()))))
    }

    fn module(&mut self, _: &str) -> Option<Value> {
        None
    }

    fn call(&mut self, object: &Rc<dyn Foreign>, name: &str, _: &[Given]) -> Result<Value, Fault> {
        match name {
            "" | "value" => {
                let cells = self.cells.borrow();
                Ok(cells
                    .get(&Self::address(object))
                    .cloned()
                    .unwrap_or(Value::Empty))
            }
            _ => Err(Fault::MEMBER),
        }
    }

    fn set(
        &mut self,
        object: &Rc<dyn Foreign>,
        name: &str,
        _: &[Given],
        value: Value,
    ) -> Result<(), Fault> {
        if !matches!(name, "" | "value") {
            return Err(Fault::MEMBER);
        }
        self.cells.borrow_mut().insert(Self::address(object), value);
        Ok(())
    }

    fn items(&mut self, _: &Rc<dyn Foreign>) -> Result<Vec<Value>, Fault> {
        Err(Fault::MEMBER)
    }

    fn bracket(&mut self, text: &str) -> Result<Value, Fault> {
        Ok(Value::object(Cell(text.to_owned())))
    }

    fn create(&mut self, _: &str) -> Option<Value> {
        None
    }

    fn message(&mut self, message: &MessageBox) -> i32 {
        self.lines.push(format!("[{}]", message.text));
        6
    }

    fn input(&mut self, _: &InputBox) -> Option<String> {
        Some("ответ".to_owned())
    }

    fn print(&mut self, line: &str) {
        self.lines.push(line.to_owned());
    }

    fn now(&mut self) -> f64 {
        46_378.5
    }
}

fn standard(text: &str) -> Source {
    Source {
        name: "Module1".to_owned(),
        kind: SourceKind::Standard,
        text: text.to_owned(),
    }
}

fn execute(sources: &[Source], limits: Limits) -> Result<Vec<String>, Box<Failure>> {
    let program = Program::new(sources, "").unwrap_or_else(|own| panic!("{}", own.problem));
    let mut sheet = Sheet::default();
    let stop = Arc::new(AtomicBool::new(false));
    let mut machine = Machine::new(Rc::new(program), &mut sheet, limits, stop)?;
    machine.call("Module1", "Main", Vec::new())?;
    drop(machine);
    Ok(sheet.lines)
}

/// Строки, которые напечатал макрос.
fn lines(text: &str) -> Vec<String> {
    let sources = [standard(text)];
    execute(&sources, Limits::default()).unwrap_or_else(|own| panic!("{own}"))
}

#[test]
fn loops_and_conditions_run() {
    let text = "Sub Main()\nDim i As Long, s As String\n\
        For i = 10 To 1 Step -3\ns = s & i & \";\"\nNext\nDebug.Print s\n\
        Do While i < 3\ni = i + 1\nIf i = 1 Then Exit Do\nLoop\nDebug.Print i\n\
        Select Case i\nCase 5 To 9: Debug.Print \"no\"\nCase Is < 2, 7: Debug.Print \"yes\"\n\
        Case Else: Debug.Print \"else\"\nEnd Select\nEnd Sub";
    assert_eq!(lines(text), ["10;7;4;1;", " 1 ", "yes"]);
}

#[test]
fn arguments_go_by_reference_and_by_value() {
    let text = "Sub Change(a As Long, ByVal b As Long, Optional c As Variant)\n\
        a = a + 1: b = b + 1\nDebug.Print IsMissing(c)\nEnd Sub\n\
        Function Twice(x)\nTwice = x * 2\nEnd Function\n\
        Sub Main()\nDim a As Long, b As Long, m(1 To 2) As Long\n\
        Change a, b\nChange m(2), (a), 5\nDebug.Print a; b; m(2); Twice(Twice(3))\nEnd Sub";
    assert_eq!(lines(text), ["True", "False", " 1  0  1  12 "]);
}

#[test]
fn errors_are_caught_by_the_code() {
    let text = "Sub Main()\nOn Error GoTo wrong\nDim x\nx = 1 / 0\nDebug.Print \"after\"\n\
        On Error Resume Next\nErr.Raise 1000, \"me\", \"text\"\n\
        Debug.Print Err.Number; Err.Description\nExit Sub\n\
        wrong:\nDebug.Print Err.Number\nResume Next\nEnd Sub";
    assert_eq!(lines(text), [" 11 ", "after", " 1000 text"]);
}

#[test]
fn an_error_names_its_place() {
    let text = "Sub Main()\nDim a(3)\nInner\nEnd Sub\nSub Inner()\n\nx = Left(\"a\", -1)\nEnd Sub";
    let failure = execute(&[standard(text)], Limits::default()).unwrap_err();
    assert_eq!(failure.reason, Break::Fault(Fault::ARGUMENT));
    let place = failure.location.unwrap();
    assert_eq!((place.procedure.as_str(), place.line), ("Inner", 7));
}

#[test]
fn records_and_arrays_change_in_place() {
    let text = "Type Point\nx As Long\nname As String\nEnd Type\n\
        Sub Main()\nDim p(1 To 2) As Point, q As Point, a() As Long, b\n\
        p(1).x = 5\nq = p(1)\nq.x = 6\nDebug.Print p(1).x; q.x; p(2).x\n\
        With p(2)\n.name = \"abc\"\nEnd With\nDebug.Print p(2).name\n\
        ReDim a(1 To 2)\na(2) = 7\nReDim Preserve a(1 To 3)\nb = a\nb(2) = 8\n\
        Debug.Print a(2); b(2); UBound(a)\nEnd Sub";
    assert_eq!(lines(text), [" 5  6  0 ", "abc", " 7  8  3 "]);
}

#[test]
fn classes_have_properties_events_and_an_end() {
    let class = Source {
        name: "Counter".to_owned(),
        kind: SourceKind::Class,
        text: "Private total As Long\nPublic Event Changed(ByVal v As Long)\n\
            Private Sub Class_Initialize()\ntotal = 10\nEnd Sub\n\
            Private Sub Class_Terminate()\nDebug.Print \"bye\"\nEnd Sub\n\
            Property Get Total_() As Long\nTotal_ = total\nEnd Property\n\
            Property Let Total_(v As Long)\ntotal = v\nRaiseEvent Changed(v)\nEnd Property"
            .to_owned(),
    };
    let listener = Source {
        name: "Listener".to_owned(),
        kind: SourceKind::Class,
        text: "Public WithEvents Source_ As Counter\n\
            Private Sub Source__Changed(ByVal v As Long)\nDebug.Print \"event\"; v\nEnd Sub\n\
            Sub Hold(c As Counter)\nSet Source_ = c\nEnd Sub"
            .to_owned(),
    };
    let text = "Sub Main()\nDim c As New Counter, l As New Listener\nl.Hold c\n\
        c.Total_ = c.Total_ + 1\nDebug.Print c.Total_\nSet l = Nothing\nSet c = Nothing\n\
        Debug.Print \"end\"\nEnd Sub";
    let lines = execute(&[standard(text), class, listener], Limits::default()).unwrap();
    assert_eq!(lines, ["event 11 ", " 11 ", "bye", "end"]);
}

#[test]
fn collections_dictionaries_and_expressions_work() {
    let text = "Sub Main()\nDim c As New Collection, d, r, v\n\
        c.Add 1, \"a\": c.Add 2, \"b\", Before:=1\n\
        For Each v In c\nDebug.Print v;\nNext\nDebug.Print c(\"A\")\n\
        Set d = CreateObject(\"Scripting.Dictionary\")\nd(\"x\") = 1: d(\"x\") = d(\"x\") + 1\n\
        Debug.Print d(\"x\"); d.Count; d.Exists(\"y\")\n\
        Set r = CreateObject(\"VBScript.RegExp\")\nr.Pattern = \"(\\d+)-(\\d+)\"\n\
        Debug.Print r.Replace(\"10-20\", \"$2-$1\"); r.Execute(\"a 1-2\")(0).SubMatches(1)\nEnd Sub";
    assert_eq!(lines(text), [" 2 ", " 1 ", " 1 ", " 2  1 False", "20-102"]);
}

#[test]
fn the_document_is_reached_through_the_host() {
    let text = "Sub Main()\nRange(\"A1\") = 5\nRange(\"A2\").Value = Range(\"A1\") + 1\n\
        Dim r: Set r = Range(\"A2\")\nDebug.Print r; [A1]\nMsgBox \"hi\"\nEnd Sub";
    assert_eq!(lines(text), [" 6  5 ", "[hi]"]);
}

#[test]
fn functions_answer_like_in_office() {
    let text = "Sub Main()\n\
        Debug.Print InStr(\"abcabc\", \"c\"); InStrRev(\"abcabc\", \"b\"); Mid(\"abcdef\", 2, 3)\n\
        Debug.Print Join(Split(\"a,b,c\", \",\"), \"+\"); Replace(\"aXbx\", \"x\", \"-\", , , 1)\n\
        Debug.Print Format(1234.5, \"#,##0.00\"); \" \"; Format(#2/1/2026#, \"yyyy-mm-dd\")\n\
        Debug.Print DateDiff(\"m\", #1/31/2026#, #3/1/2026#); DateAdd(\"m\", 1, #1/31/2026#)\n\
        Debug.Print Round(2.5); Int(-1.5); Fix(-1.5); Hex(255); Val(\"12abc\")\n\
        Debug.Print TypeName(1& * 2); IIf(True, \"y\", \"n\"); Weekday(#12/22/2026#)\nEnd Sub";
    let expected = [
        " 3  5 bcd",
        "a+b+ca-b-",
        "1,234.50 2026-02-01",
        " 2 2/28/2026",
        " 2 -2 -1 FF 12 ",
        "Longy 3 ",
    ];
    assert_eq!(lines(text), expected);
}

#[test]
fn files_and_programs_stop_the_macro_even_with_resume_next() {
    for line in [
        "Shell \"calc\"",
        "Open \"a\" For Input As #1",
        "Kill \"a\"",
        "x = Environ(1)",
    ] {
        let text = format!("Sub Main()\nOn Error Resume Next\n{line}\nEnd Sub");
        let failure = execute(&[standard(&text)], Limits::default()).unwrap_err();
        assert!(matches!(failure.reason, Break::Blocked(_)), "{line}");
    }
    let text =
        "Declare Sub Sleep Lib \"kernel32\" (ByVal ms As Long)\nSub Main()\nSleep 5\nEnd Sub";
    let failure = execute(&[standard(text)], Limits::default()).unwrap_err();
    assert!(matches!(failure.reason, Break::Blocked(_)));
}

#[test]
fn limits_stop_the_macro() {
    let limits = Limits {
        time: Duration::from_millis(200),
        memory: 16 * 1024 * 1024,
        ..Limits::default()
    };
    let reason = |text: &str| execute(&[standard(text)], limits).unwrap_err().reason;
    let forever = "Sub Main()\nOn Error Resume Next\nDo\nLoop\nEnd Sub";
    assert_eq!(reason(forever), Break::Time);
    let greedy = "Sub Main()\nDim s\ns = \"aaaaaaaa\"\nDo\ns = s & s\nLoop\nEnd Sub";
    assert_eq!(reason(greedy), Break::Memory);
}

#[test]
fn deep_recursion_and_long_chains_do_not_break_the_program() {
    let done = ro_basic::isolated(|| {
        let endless = "Sub Main()\nMain\nEnd Sub";
        let failure = execute(&[standard(endless)], Limits::default()).unwrap_err();
        assert_eq!(failure.reason, Break::Fault(Fault::STACK));
        let node = Source {
            name: "Node".to_owned(),
            kind: SourceKind::Class,
            text: "Public Rest As Node".to_owned(),
        };
        let chain = "Sub Main()\nDim a As Node, b As Node, i\nFor i = 1 To 100000\n\
            Set b = New Node\nSet b.Rest = a\nSet a = b\nNext\nDebug.Print \"ok\"\nEnd Sub";
        let lines = execute(&[standard(chain), node], Limits::default()).unwrap();
        assert_eq!(lines, ["ok"]);
    });
    assert!(done.unwrap().is_some());
}
