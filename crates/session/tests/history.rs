use ro_i18n::Phrase;
use ro_session::{MergeKey, Model, Session, Transaction};

#[derive(Debug, Clone, Default)]
struct Notes(Vec<String>);

#[derive(Debug, Clone)]
enum Edit {
    Push(String),
    Pop,
    Set(usize, String),
}

#[derive(Debug)]
struct Rejected;

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("операция отклонена")
    }
}

impl std::error::Error for Rejected {}

impl Model for Notes {
    type Operation = Edit;
    type Selection = usize;
    type Error = Rejected;

    fn apply(&mut self, operation: &Edit) -> Result<Edit, Rejected> {
        match operation {
            Edit::Push(text) => {
                self.0.push(text.clone());
                Ok(Edit::Pop)
            }
            Edit::Pop => self.0.pop().map(Edit::Push).ok_or(Rejected),
            Edit::Set(index, text) => {
                let slot = self.0.get_mut(*index).ok_or(Rejected)?;
                Ok(Edit::Set(*index, std::mem::replace(slot, text.clone())))
            }
        }
    }
}

fn push(text: &str) -> Transaction<Notes> {
    Transaction::single(Phrase::new("Добавить", "Add"), Edit::Push(text.into()))
}

#[test]
fn undo_restores_text_and_selection() {
    let mut session = Session::new(Notes::default());
    session.select(7);
    session.commit(push("а").select(1)).unwrap();
    assert_eq!((session.model().0.len(), *session.selection()), (1, 1));
    assert!(session.undo());
    assert_eq!((session.model().0.len(), *session.selection()), (0, 7));
    assert!(session.redo());
    assert_eq!((session.model().0.len(), *session.selection()), (1, 1));
    assert!(!session.redo());
}

#[test]
fn new_edit_drops_redo_branch() {
    let mut session = Session::new(Notes::default());
    session.commit(push("а")).unwrap();
    session.undo();
    session.commit(push("б")).unwrap();
    assert!(!session.can_redo());
    assert_eq!(session.model().0, ["б"]);
}

#[test]
fn failed_group_leaves_document_untouched() {
    let mut session = Session::new(Notes::default());
    session.commit(push("а")).unwrap();
    let revision = session.revision();
    let group = Transaction::new(
        Phrase::new("Группа", "Group"),
        vec![Edit::Set(0, "б".into()), Edit::Set(9, "в".into())],
    );
    assert!(session.commit(group).is_err());
    assert_eq!(session.model().0, ["а"]);
    assert_eq!(session.revision(), revision);
    assert_eq!(session.undo_depth(), 1);
}

#[test]
fn merged_typing_is_one_step() {
    let mut session = Session::new(Notes::default());
    for text in ["п", "р", "и"] {
        session.commit_merging(push(text), MergeKey(1)).unwrap();
    }
    session.commit_merging(push("!"), MergeKey(2)).unwrap();
    assert_eq!(session.undo_depth(), 2);
    session.undo();
    session.undo();
    assert!(session.model().0.is_empty());
    session.redo();
    assert_eq!(session.model().0, ["п", "р", "и"]);
}

#[test]
fn saved_mark_follows_content() {
    let mut session = Session::new(Notes::default());
    session.commit(push("а")).unwrap();
    let written = session.revision();
    session.commit(push("б")).unwrap();
    assert!(
        !session.mark_saved(written),
        "во время записи появилась новая правка"
    );
    assert!(session.is_dirty());
    assert!(session.mark_saved(session.revision()));
    session.commit(push("в")).unwrap();
    session.undo();
    assert!(!session.is_dirty(), "отмена вернула сохранённое содержимое");
    session.undo();
    assert!(session.is_dirty());
}

#[test]
fn typing_after_save_starts_new_step() {
    let mut session = Session::new(Notes::default());
    session.commit_merging(push("а"), MergeKey(1)).unwrap();
    session.mark_saved(session.revision());
    session.commit_merging(push("б"), MergeKey(1)).unwrap();
    session.undo();
    assert_eq!(session.model().0, ["а"]);
    assert!(!session.is_dirty());
}

#[test]
fn typing_goes_on_while_a_leader_confirms_it() {
    let mut session = Session::new(Notes::default());
    for text in ["а", "б", "в"] {
        session.commit_merging(push(text), MergeKey(1)).unwrap();
        assert!(session.is_dirty());
        session.mark_delivered();
        assert!(!session.is_dirty());
    }
    session.undo();
    assert!(session.model().0.is_empty());
    assert!(session.is_dirty(), "об отмене ведущий ещё не знает");
}

#[test]
fn documents_have_distinct_ids() {
    let first = Session::new(Notes::default());
    let second = Session::new(Notes::default());
    assert_ne!(first.id(), second.id());
}

#[test]
fn a_tape_replays_only_the_steps_after_the_mark() {
    let key = MergeKey(1);
    let mut session = Session::new(Notes::default());
    session.commit_merging(push("до"), key).unwrap();
    let mark = session.mark();
    // Прежний шаг с тем же ключом новую правку не поглощает.
    session.commit_merging(push("а").select(1), key).unwrap();
    session.commit(push("лишнее")).unwrap();
    session.undo();
    session.commit(push("б").select(2)).unwrap();

    let mut tape = session.tape(&mark);
    assert!(!tape.is_empty() && tape.rewind());
    let first = tape.play().unwrap();
    assert_eq!((first.was.0.len(), first.now.0.len()), (1, 2));
    assert_eq!((*first.before, *first.after), (0, 1));
    assert_eq!(tape.play().unwrap().now.0, ["до", "а", "б"]);
    assert!(tape.play().is_none());
    assert_eq!(session.model().0.len(), 3);
}
