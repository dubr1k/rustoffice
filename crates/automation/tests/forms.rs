//! Формы: события элементов, показ и закрытие.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ro_automation::{Act, Deed, Desk, Errand, InputBox, MessageBox, Shown, Stopped};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_macros::{Control, ControlKind, Form, Module, ModuleKind, Project};

/// Человек, который действует по списку.
#[derive(Default)]
struct Person {
    acts: VecDeque<Act>,
    printed: Vec<String>,
    shown: Vec<Arc<Shown>>,
}

impl Desk for Person {
    fn message(&mut self, _: &MessageBox) -> i32 {
        1
    }

    fn input(&mut self, _: &InputBox) -> Option<String> {
        None
    }

    fn print(&mut self, line: &str) {
        self.printed.push(line.to_owned());
    }

    fn now(&mut self) -> f64 {
        46_000.5
    }

    fn show_forms(&mut self, forms: Arc<Shown>) {
        self.shown.push(forms);
    }

    fn attend(&mut self, _: bool) -> Option<Deed> {
        let act = self.acts.pop_front()?;
        Some(Deed {
            number: 1,
            pane: 0,
            act,
        })
    }
}

fn control(name: &str, kind: ControlKind) -> Control {
    Control {
        name: name.into(),
        kind,
        ..Control::default()
    }
}

/// Форма с полем (0), кнопкой (1), двумя переключателями (2 и 3) и списком (4).
fn form() -> Form {
    Form {
        caption: "Form".into(),
        width: 200.0,
        height: 100.0,
        controls: vec![
            control("TextBox1", ControlKind::TextBox),
            control("Button1", ControlKind::CommandButton),
            control("One", ControlKind::OptionButton),
            control("Two", ControlKind::OptionButton),
            control("List1", ControlKind::ListBox),
        ],
        ..Form::default()
    }
}

fn run(main: &str, code: &str, acts: Vec<Act>) -> Result<Person, Stopped> {
    let project = Project {
        modules: vec![
            Module {
                name: "Module1".into(),
                code: format!("Sub Main()\n{main}\nEnd Sub\n"),
                ..Module::default()
            },
            Module {
                name: "UserForm1".into(),
                kind: ModuleKind::Form,
                code: code.into(),
                form: Some(form()),
                ..Module::default()
            },
        ],
        ..Project::default()
    };
    let mut document = OpenDocument::blank(DocumentKind::Sheets, &OpenOptions::default()).unwrap();
    if let OpenDocument::Sheets(own) = &mut document {
        let project = Some(Arc::new(project));
        own.session.brief(|model| model.macros = project);
    }
    let place = ("Module1", "Main");
    let errand = Errand::new(&document, "Test".into(), place, Language::English).unwrap();
    let mut person = Person {
        acts: acts.into(),
        ..Person::default()
    };
    errand.run(&mut person, Arc::new(AtomicBool::new(false)))?;
    Ok(person)
}

#[test]
fn button_reads_the_field_and_closes_the_form() {
    let code = "
Private Sub UserForm_Initialize()
    TextBox1 = \"start\"
    Caption = \"Title\"
End Sub
Private Sub Button1_Click()
    Debug.Print TextBox1.Text
    Unload Me
End Sub
Private Sub UserForm_QueryClose(Cancel As Integer, CloseMode As Integer)
    Debug.Print \"close\"; CloseMode
End Sub
Private Sub UserForm_Terminate()
    Debug.Print \"bye\"
End Sub";
    let acts = vec![Act::Type(0, "name".into()), Act::Press(Some(1))];
    let person = run("UserForm1.Show\nDebug.Print \"after\"", code, acts).unwrap();
    assert_eq!(person.printed, ["name", "close 1 ", "bye", "after"]);
    let first = &person.shown[0].panes[0].1;
    assert_eq!(first.caption, "Title");
    assert_eq!(first.items[0].control.value, "start");
    assert!(person.shown.last().unwrap().panes.is_empty());
}

#[test]
fn handler_refuses_a_key_and_keeps_the_focus() {
    let code = "
Private Sub TextBox1_KeyPress(ByVal KeyAscii As MSForms.ReturnInteger)
    If KeyAscii < 48 Or KeyAscii > 57 Then KeyAscii = 0
End Sub
Private Sub TextBox1_Exit(ByVal Cancel As MSForms.ReturnBoolean)
    Debug.Print \"exit \" & TextBox1
    If Len(TextBox1) < 2 Then Cancel = True
End Sub
Private Sub Button1_Click()
    Debug.Print \"click\"
    Me.Hide
End Sub";
    let acts = vec![
        Act::Focus(0),
        Act::Type(0, "a".into()),
        Act::Type(0, "1".into()),
        Act::Press(Some(1)),
        Act::Type(0, "12".into()),
        Act::Press(Some(1)),
    ];
    let person = run(
        "UserForm1.Show\nDebug.Print UserForm1.TextBox1.Value",
        code,
        acts,
    );
    let person = person.unwrap();
    assert_eq!(person.printed, ["exit 1", "exit 12", "click", "12"]);
}

#[test]
fn options_and_lists_tell_about_changes() {
    let code = "
Private Sub UserForm_Initialize()
    List1.AddItem \"a\"
    List1.AddItem \"b\"
    List1.List(1, 1) = \"second\"
    One = True
End Sub
Private Sub One_Change()
    Debug.Print \"one\"; One.Value
End Sub
Private Sub Two_Click()
    Debug.Print \"two\"
End Sub
Private Sub List1_Click()
    Debug.Print List1.Value & List1.List(List1.ListIndex, 1)
End Sub";
    let acts = vec![Act::Press(Some(3)), Act::Choose(4, vec![1]), Act::Close];
    let person = run("UserForm1.Show", code, acts).unwrap();
    assert_eq!(person.printed, ["oneTrue", "oneFalse", "two", "bsecond"]);
}

#[test]
fn class_listens_to_a_control_made_by_code() {
    let code = "
Private WithEvents Extra As MSForms.CommandButton
Private Sub UserForm_Initialize()
    Set Extra = Me.Controls.Add(\"Forms.CommandButton.1\", \"New1\")
End Sub
Private Sub Extra_Click()
    Debug.Print \"extra\"
    Unload Me
End Sub";
    let person = run("UserForm1.Show", code, vec![Act::Press(Some(5))]).unwrap();
    assert_eq!(person.printed, ["extra"]);
}

#[test]
fn person_who_leaves_stops_the_macro() {
    let stopped = run("UserForm1.Show", "", Vec::new());
    assert!(matches!(stopped, Err(Stopped::Failure(_))));
}
