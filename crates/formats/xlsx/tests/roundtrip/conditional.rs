use ro_calc::{Cell, Range};
use ro_sheets::{
    Bound, BoundKind, Comparison, Condition, ConditionalRule, DataBar, Highlights, IconRule,
    IconSet, ScaleStop, TextMatch,
};

use crate::support::{Parts, open, original, part};

fn area(text: &str) -> Vec<Range> {
    vec![Range::parse(text).unwrap()]
}

#[test]
fn file_rules_are_shown() {
    let opened = open(Parts::default());
    let model = opened.session.model();
    let sheet = model.first_sheet().unwrap();
    let rules = model.rules(sheet);
    assert_eq!(rules.len(), 1);
    assert_eq!(
        rules[0].condition,
        Condition::Compare {
            comparison: Comparison::Greater,
            first: "5".into(),
            second: None
        }
    );
}

#[test]
fn every_kind_survives_saving() {
    let mut opened = open(Parts::default());
    let sheet = opened.session.model().first_sheet().unwrap();
    let bound = |kind, value: &str| Bound::new(kind, value);
    let conditions = [
        Condition::Formula("A2>$B$2".into()),
        Condition::Text {
            kind: TextMatch::Begins,
            text: "a \"<b>\"".into(),
        },
        Condition::Top {
            count: 3,
            is_percent: true,
            is_bottom: true,
        },
        Condition::Scale(vec![
            ScaleStop {
                bound: bound(BoundKind::Least, ""),
                color: [255, 0, 0],
            },
            ScaleStop {
                bound: bound(BoundKind::Percentile, "90"),
                color: [0, 255, 0],
            },
        ]),
        Condition::Bar(DataBar::new([1, 2, 3])),
        Condition::Icons(IconRule::new(IconSet::Quarters5)),
    ];
    for condition in conditions {
        let mut rule = ConditionalRule::new(area("A2:B4"), condition);
        if rule.condition.has_format() {
            rule.format.fill = Some([255, 199, 206]);
            rule.format.bold = Some(true);
        }
        let edit = opened.session.model().add_rule(sheet, rule, 0).unwrap();
        opened.session.commit(edit).unwrap();
    }
    let (package, saved) = opened.save();
    let expected = opened.session.model().rules(sheet);
    let id = saved.session.model().first_sheet().unwrap();
    assert_eq!(saved.session.model().rules(id), expected);
    let styles = part(&package, "xl/styles.xml");
    assert_eq!(styles.matches("<bgColor rgb=\"FFFFC7CE\"/>").count(), 1);
    // Без правил лист возвращается к исходному виду.
    while opened.session.undo() {}
    let (package, _) = opened.save();
    let name = "xl/worksheets/sheet1.xml";
    assert_eq!(part(&package, name), original(&opened, name));
}

#[test]
fn older_rules_win_and_ranges_split() {
    let mut opened = open(Parts::default());
    let sheet = opened.session.model().first_sheet().unwrap();
    let condition = Condition::Formula("A2>0".into());
    let mut rule = ConditionalRule::new(area("A2:A4"), condition);
    rule.format.fill = Some([1, 2, 3]);
    let edit = opened.session.model().add_rule(sheet, rule, 0).unwrap();
    opened.session.commit(edit).unwrap();
    let model = opened.session.model();
    let looks = Highlights::new(model, sheet).looks(model, &[Cell::new(1, 0), Cell::new(0, 0)]);
    assert_eq!(looks[0].format.fill, Some([1, 2, 3]));
    assert!(looks[1].is_plain());
    let hole = Range::parse("A2").unwrap();
    let edit = model.clear_rules(sheet, hole).unwrap();
    opened.session.commit(edit).unwrap();
    let rules = opened.session.model().rules(sheet);
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].area(), "A3:A4");
    assert_eq!(rules[0].condition, Condition::Formula("A3>0".into()));
}
