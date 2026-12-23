use super::*;

fn body(text: &str) -> Vec<Statement> {
    let text = format!("Sub Test()\n{text}\nEnd Sub\n");
    let module = parse(&text, "").unwrap_or_else(|problem| panic!("{problem}"));
    let own = module.procedures.into_iter().next().unwrap();
    own.body.into_iter().map(|line| line.statement).collect()
}

fn name(own: &str) -> Expr {
    Expr::Name(own.into())
}

#[test]
fn calls_differ_from_assignments() {
    let own = body("Foo (x)\nFoo(1) = 2\nFoo x, , y:=3\nBar.Baz\nMid(s, 2) = \"a\"");
    let Statement::Call(Expr::Call(_, arguments)) = &own[0] else {
        panic!("{:?}", own[0]);
    };
    assert!(matches!(arguments[0].value, Some(Expr::Group(_))));
    assert!(matches!(own[1], Statement::Let(Expr::Call(..), _)));
    let Statement::Call(Expr::Call(_, arguments)) = &own[2] else {
        panic!("{:?}", own[2]);
    };
    assert_eq!(arguments.len(), 3);
    assert!(arguments[1].value.is_none());
    assert_eq!(arguments[2].name.as_deref(), Some("y"));
    assert!(matches!(own[3], Statement::Call(Expr::Member(..))));
    assert!(matches!(own[4], Statement::Mid(_, _, None, _)));
}

#[test]
fn operators_follow_their_order() {
    let own = body("x = -2 ^ 2 + 3 * 4 & \"a\" = b And Not c");
    let Statement::Let(_, Expr::Binary(Binary::And, left, right)) = &own[0] else {
        panic!("{own:?}");
    };
    assert!(matches!(**left, Expr::Binary(Binary::Equal, ..)));
    assert_eq!(**right, Expr::Unary(Unary::Not, Box::new(name("c"))));
}

#[test]
fn one_next_closes_two_loops() {
    let own = body("For i = 1 To 2\nFor j = 1 To 2\nx = 1\nNext j, i\ny = 2");
    assert_eq!(own.len(), 2);
    let Statement::For { body, .. } = &own[0] else {
        panic!("{own:?}");
    };
    assert_eq!(body.len(), 1);
}

#[test]
fn short_conditions_keep_their_else() {
    let own =
        body("If a Then b = 1: c = 2 Else d = 3\nIf a Then\nb = 1\nElseIf c Then\nElse\nEnd If");
    let Statement::If(branches, Some(other)) = &own[0] else {
        panic!("{own:?}");
    };
    assert_eq!((branches[0].1.len(), other.len()), (2, 1));
    assert!(matches!(&own[1], Statement::If(branches, Some(_)) if branches.len() == 2));
}

#[test]
fn files_are_recognized_and_blocked() {
    let own = body("Open \"a\" For Input As #1\nLine Input #1, s\nClose #1\nPrint #1, 2");
    assert!(own.iter().all(|own| matches!(own, Statement::Blocked(_))));
}

#[test]
fn problems_name_their_line() {
    let problem = parse("Sub A()\n\nx = )\nEnd Sub", "").unwrap_err();
    assert_eq!((problem.line, problem.word.as_str()), (3, ")"));
    assert!(parse("Sub A()\nIf x Then\nEnd Sub", "").is_err());
}

#[test]
fn conditions_of_the_build_keep_line_numbers() {
    let text = "#If Mac Then\nplain nonsense\n#Else\nSub A()\nEnd Sub\n#End If\n";
    let module = parse(text, "").unwrap();
    assert_eq!(module.procedures[0].first, 4);
}

#[test]
fn declarations_are_collected() {
    let text = "Option Explicit\nOption Base 1\nPublic a As Long, b(1 To 3) As String\n\
        Private Const C$ = \"x\"\nPrivate Type T\n x As Double\nEnd Type\n\
        Enum E\n one = 1\n two\nEnd Enum\n\
        Private Declare PtrSafe Function F Lib \"k\" (ByVal a As Long) As Long\n\
        Property Get P(Optional ByVal n As Long = 5) As Variant\nEnd Property\n";
    let module = parse(text, "").unwrap();
    assert!(module.is_explicit && module.base == 1);
    assert_eq!(module.variables.len(), 2);
    assert_eq!(module.records[0].fields.len(), 1);
    assert_eq!(module.enumerations[0].items.len(), 2);
    assert_eq!(&*module.external[0], "f");
    assert_eq!(module.procedures[0].form, Form::Get);
    assert!(module.procedures[0].parameters[0].default.is_some());
}
