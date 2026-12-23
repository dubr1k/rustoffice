//! Запись примечаний изменившегося листа. Нетронутые записи остаются прежними.

mod frames;
mod notes;
mod people;
mod threads;

use ro_calc::Cell;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_text};
use ro_comments::{Remark, Signature};
use ro_i18n::Language;
use ro_opc::Package;
use ro_sheets::SheetComment;

use super::parts::{HEAD, append, free_part};
use crate::XlsxError;
use crate::read::comments::{created, parts, read};
use crate::text::escape_marks;

/// Что стало с примечанием.
enum Change<'a> {
    Remove(&'a SheetComment),
    Rewrite(&'a SheetComment),
    Add(&'a SheetComment),
}

/// Содержимое без номеров: в файл они не попадают.
pub(crate) fn plain(comment: &SheetComment) -> impl PartialEq + '_ {
    let remarks = comment.thread.remarks();
    let remarks: Vec<(&Signature, &str)> = remarks
        .map(|remark| (&remark.signature, remark.text.as_str()))
        .collect();
    (
        comment.cell,
        comment.is_note,
        comment.thread.is_resolved,
        remarks,
    )
}

/// Примечания со временем в том виде, в каком его вернёт чтение. Подпись новой
/// записи приходит без пояса.
fn settled(comments: &[SheetComment]) -> Vec<SheetComment> {
    let mut output = comments.to_vec();
    for remark in output.iter_mut().flat_map(|own| own.thread.remarks_mut()) {
        remark.signature.created = created(&remark.signature.created);
    }
    output
}

pub(crate) fn is_same(a: &[SheetComment], b: &[SheetComment]) -> bool {
    let (a, b) = (settled(a), settled(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| plain(a) == plain(b))
}

fn compare<'a>(old: &'a [SheetComment], new: &'a [SheetComment]) -> Vec<Change<'a>> {
    let is_pair = |a: &SheetComment, b: &SheetComment| {
        let sign = |comment: &SheetComment| comment.thread.remark.signature.clone();
        a.cell == b.cell && a.is_note == b.is_note && sign(a) == sign(b)
    };
    let gone = old
        .iter()
        .filter(|old| !new.iter().any(|new| is_pair(old, new)))
        .map(Change::Remove);
    let rest = new
        .iter()
        .filter_map(|new| match old.iter().find(|old| is_pair(old, new)) {
            Some(old) if plain(old) == plain(new) => None,
            Some(_) => Some(Change::Rewrite(new)),
            None => Some(Change::Add(new)),
        });
    gone.chain(rest).collect()
}

/// `patch` — правка самого листа: в нём стоит ссылка на рамки примечаний.
pub(super) fn write(
    package: &mut Package,
    main: &str,
    sheet: &str,
    tree: &XmlTree,
    wanted: &[SheetComment],
    language: Language,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let people = crate::read::comments::people(package, main)?;
    let known = read(package, sheet, &people, &mut 0)?;
    let wanted = settled(wanted);
    let changes = compare(&known, &wanted);
    let has_threads = wanted.iter().any(|comment| !comment.is_note);
    let marks = threads::write(package, main, sheet, &changes, has_threads)?;
    notes::write(package, sheet, &changes, &marks, language)?;
    frames::write(package, sheet, tree, &changes, patch)?;
    if wanted.is_empty() {
        // Пустые части Excel не ждёт, а имена авторов в них лишние.
        for kind in ["threadedComment", "comments"] {
            for part in parts(package, sheet, kind)? {
                package.remove_part(sheet, &part)?;
            }
        }
    }
    Ok(())
}

fn is_at(tree: &XmlTree, node: NodeId, cell: Cell) -> bool {
    crate::read::comments::cell(tree, node) == Some(cell)
}

fn text_of(text: &str) -> String {
    escape_text(&escape_marks(text)).to_string()
}

/// Текст, который увидит прежняя версия Excel вместо обсуждения.
fn placeholder(comment: &SheetComment, language: Language) -> String {
    let indent = |remark: &Remark| format!("    {}", remark.text.replace('\n', "\n    "));
    let mut output = language
        .pick(
            "[Цепочка примечаний]\n\nВаша версия Excel позволяет читать эту цепочку примечаний, но все изменения в ней будут удалены, если файл откроют в более новой версии Excel. Подробнее: https://go.microsoft.com/fwlink/?linkid=870924\n\nПримечание:\n",
            "[Threaded comment]\n\nYour version of Excel allows you to read this threaded comment; however, any edits to it will get removed if the file is opened in a newer version of Excel. Learn more: https://go.microsoft.com/fwlink/?linkid=870924\n\nComment:\n",
        )
        .to_owned();
    output.push_str(&indent(&comment.thread.remark));
    for reply in &comment.thread.replies {
        output.push_str(language.pick("\nОтвет:\n", "\nReply:\n"));
        output.push_str(&indent(reply));
    }
    output
}
