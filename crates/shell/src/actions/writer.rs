//! Действия в тексте DOCX.

use ro_i18n::{Language, Localize};
use ro_writer::{
    Alignment, Axis, BookmarkEdit, Control, ControlEdit, Document, EditError, FieldEdit,
    FormatChange, LayoutEdit, ListEdit, ListPreset, NoteEdit, Owner, Position, ProtectionMode,
    ReviewScope, Selection, StyleEdit, StyleKind, TextFormat, WriterSession, WriterTransaction,
};

use super::{Action, Align, ChartAction, FigureAction, Line, ListKind, TextState, unsuitable};

pub(super) fn run(
    session: &mut WriterSession,
    action: &Action,
    language: Language,
    gesture: Option<ro_session::MergeKey>,
) -> Result<(), String> {
    let document = session.model();
    let selection = *session.selection();
    let current = state(session);
    let format = |change: FormatChange| document.set_format(&word(document, selection), change);
    let transaction = match action {
        Action::SelectAll => {
            if let Some(all) = whole(document) {
                session.select(all);
            }
            return Ok(());
        }
        Action::OpenBand(Some(index)) => {
            let end = document.section_end(selection.head.paragraph);
            let place = document.band_place(end, *index);
            let result = ro_writer::open_band(session, place);
            return result.map_err(|error| error.localize(language));
        }
        Action::OpenBand(None) => {
            ro_writer::close_band(session);
            return Ok(());
        }
        Action::InsertNumber(number) => document.insert_number(&selection, *number),
        Action::Delete => document.delete_selection(&selection),
        Action::Bold => format(FormatChange::Bold(!current.bold)),
        Action::Italic => format(FormatChange::Italic(!current.italic)),
        Action::Underline => format(FormatChange::Underline(!current.underline)),
        Action::Strike => format(FormatChange::Strike(!current.strike)),
        Action::Size(points) => format(FormatChange::HalfPoints(
            (points * 2.0).round().clamp(2.0, 3276.0) as u16,
        )),
        Action::Color(color) => format(FormatChange::Color(*color)),
        Action::Font(name) => format(FormatChange::Font(name.clone())),
        Action::TextStyle(style) => format(FormatChange::Style(style.clone())),
        Action::Styling(edit @ StyleEdit::Create(_, StyleKind::Character)) => {
            document.edit_style(&word(document, selection), edit)
        }
        Action::Styling(edit) => document.edit_style(&selection, edit),
        Action::Insert(line) => {
            document.layout_edit(&selection, &LayoutEdit::InsertLine(axis(*line), false))
        }
        Action::Remove(line) => {
            document.layout_edit(&selection, &LayoutEdit::RemoveLine(axis(*line)))
        }
        Action::Layout(edit) => document.layout_edit(&selection, edit),
        Action::PageRule(rule, enabled) => document.set_page_rule(&selection, *rule, *enabled),
        Action::Align(align) => document.set_alignment(&selection, alignment(*align)),
        Action::List(ListKind::None) => document.set_list(&selection, None),
        Action::List(ListKind::Bullets) => document.make_list(&selection, ListPreset::Bullets),
        Action::List(ListKind::Numbers) => document.make_list(&selection, ListPreset::Numbers),
        Action::Listing(edit) => document.edit_list(&selection, edit),
        Action::Heading(0) => document.set_style(&selection, None),
        Action::Heading(level) => document.set_heading(&selection, *level),
        Action::Style(style) => document.set_style(&selection, style.as_deref()),
        Action::ResolveRevision(accept) => match document.review_scope(&selection) {
            Some(scope) => document.resolve_revisions(&scope, *accept, Some(selection.head)),
            None => return Err(unsuitable(language)),
        },
        Action::ResolveAll(accept) => {
            let all = ReviewScope::default();
            document.resolve_revisions(&all, *accept, Some(selection.head))
        }
        Action::ToggleTracking => Ok(document.track_changes(!document.tracks_changes)),
        Action::Protection(Some(mode), password) => {
            let lock = ro_documents::lock(Owner::Word, password);
            document.protect(*mode, lock.map_err(|error| error.localize(language))?)
        }
        Action::Protection(None, password) => document.unprotect(password),
        Action::NextRevision { back } => {
            if let Some(found) = document.next_revision(&selection, *back) {
                session.select(found.selection());
            }
            return Ok(());
        }
        Action::Link(target) => document.set_link(&selection, target.as_deref()),
        Action::Mark(BookmarkEdit::Select(name)) => {
            let known = document.bookmark(name).ok_or(EditError::NoBookmark);
            let known = known.map_err(|error| error.localize(language))?;
            session.select(Selection {
                anchor: known.from,
                head: known.to,
            });
            return Ok(());
        }
        Action::Mark(BookmarkEdit::Set(name)) => document.set_bookmark(&selection, name),
        Action::Mark(BookmarkEdit::Remove(name)) => document.remove_bookmark(name),
        Action::Control(edit) => document.edit_controls(&selection, edit),
        Action::NewControl(sort) => {
            let control = Control {
                kind: sort.kind(),
                ..Control::default()
            };
            document.insert_control(&selection, &control)
        }
        Action::Fields(edit) => document.edit_fields(&selection, edit),
        Action::Comment(edit) => document.edit_comments(&selection, edit),
        Action::Note(edit) => document.edit_note(&selection, edit),
        Action::Equation(place, text) => document.set_equation(*place, text),
        Action::InsertEquation(text) => document.insert_equation(&selection, text),
        Action::Chart(action) => chart(document, &selection, action, language)?,
        Action::Figure(FigureAction::Change(change)) => document.change_figure(&selection, change),
        Action::Figure(action) => {
            let Some(art) = action.art(FIGURE_TEXT) else {
                return Err(unsuitable(language));
            };
            let label = match action {
                FigureAction::TextBox => language.pick("Надпись", "Text box"),
                FigureAction::Diagram(_) => language.pick("Схема", "Diagram"),
                _ => language.pick("Фигура", "Shape"),
            };
            document.insert_figure(selection.head, art, label)
        }
        _ => return Err(unsuitable(language)),
    };
    commit(session, transaction, language, gesture)
}

/// Кегль надписей новой диаграммы в сотых долях пункта.
const CHART_TEXT: u32 = 1000;
/// Кегль текста новой фигуры: обычный размер текста Word.
const FIGURE_TEXT: u32 = 1100;

fn chart(
    document: &Document,
    selection: &Selection,
    action: &ChartAction,
    language: Language,
) -> Result<Result<WriterTransaction, EditError>, String> {
    if let ChartAction::Add(kind) = action {
        let made = super::chart::create(*kind, (&document.theme, CHART_TEXT), language)?;
        let label = language.pick("Диаграмма", "Chart");
        return Ok(document.insert_chart(selection.head, made, label));
    }
    let known = document.chart(selection);
    let known = known.and_then(|own| Some((&own.look, own.source.as_deref()?)));
    let known = known.ok_or_else(|| unsuitable(language))?;
    let made = super::chart::change(known, action, &document.theme, language);
    let made = made.ok_or_else(|| unsuitable(language))??;
    Ok(document.set_chart(selection, made))
}

fn commit(
    session: &mut WriterSession,
    transaction: Result<WriterTransaction, EditError>,
    language: Language,
    gesture: Option<ro_session::MergeKey>,
) -> Result<(), String> {
    let transaction = transaction.map_err(|error| error.localize(language))?;
    let result = super::commit_step(session, transaction, gesture);
    result.map_err(|error| error.localize(language))
}

pub(super) fn paste(
    session: &mut WriterSession,
    text: &str,
    language: Language,
) -> Result<(), String> {
    let transaction = session.model().insert_text(session.selection(), text);
    commit(session, transaction, language, None)
}

/// Что остаётся доступным при ограничении правки.
fn is_allowed(mode: ProtectionMode, action: &Action) -> bool {
    match action {
        Action::SelectAll
        | Action::NextRevision { .. }
        | Action::OpenBand(_)
        | Action::Protection(..)
        | Action::Mark(BookmarkEdit::Select(_))
        | Action::Control(ControlEdit::Select(_)) => true,
        Action::Comment(_) => {
            matches!(
                mode,
                ProtectionMode::Comments | ProtectionMode::TrackedChanges
            )
        }
        Action::Control(ControlEdit::Fill(..)) => mode == ProtectionMode::Forms,
        Action::Delete => matches!(mode, ProtectionMode::Forms | ProtectionMode::TrackedChanges),
        Action::Note(NoteEdit::Insert(..))
        | Action::InsertEquation(_)
        | Action::InsertNumber(_)
        | Action::Fields(FieldEdit::Insert(_)) => mode == ProtectionMode::TrackedChanges,
        _ => false,
    }
}

pub(super) fn is_available(session: &WriterSession, action: &Action) -> bool {
    if let Some(protection) = &session.model().protection
        && !is_allowed(protection.mode, action)
    {
        return false;
    }
    match action {
        Action::Protection(mode, _) => mode.is_some() != session.model().protection.is_some(),
        Action::ResolveRevision(_) => {
            let document = session.model();
            document.review_scope(session.selection()).is_some()
        }
        Action::ResolveAll(_) => session.model().has_revisions(),
        Action::NextRevision { .. } => {
            let mut all = session.model().paragraphs().iter();
            all.any(|paragraph| paragraph.revisions().next().is_some())
        }
        Action::Insert(line) => session
            .model()
            .selected_lines(session.selection(), axis(*line))
            .is_some(),
        Action::Remove(line) => can_remove(session, axis(*line)),
        Action::Layout(LayoutEdit::InsertTable(..)) => {
            session.model().can_insert_table(session.selection())
        }
        Action::Layout(LayoutEdit::RemoveTable) => session
            .model()
            .removable_table(session.selection())
            .is_some(),
        Action::Layout(LayoutEdit::HeadingRows(repeats)) => {
            let doc = session.model();
            let spot = doc.heading_spot(session.selection());
            spot.is_some_and(|(table, count)| {
                let known = doc.tables[table].heading_rows();
                if *repeats { known != count } else { known > 0 }
            })
        }
        Action::Layout(LayoutEdit::MergeCells) => {
            session.model().can_merge_cells(session.selection())
        }
        Action::Layout(LayoutEdit::SplitCell) => {
            session.model().can_split_cell(session.selection())
        }
        Action::Layout(LayoutEdit::TableBorder(side, visible)) => {
            let doc = session.model();
            doc.selected_cells(session.selection())
                .and_then(|(index, ..)| doc.tables.get(index))
                .is_some_and(|table| {
                    table.can_set_borders() && table.borders.side(*side) == Some(!*visible)
                })
        }
        Action::Layout(LayoutEdit::TableBorders(visible)) => {
            let doc = session.model();
            doc.selected_cells(session.selection())
                .and_then(|(index, ..)| doc.tables.get(index))
                .is_some_and(|table| {
                    table.can_set_borders() && table.borders.visible() != Some(*visible)
                })
        }
        Action::Listing(ListEdit::Set(_)) => true,
        Action::Styling(StyleEdit::Adopt) => session.model().can_adopt_style(session.selection()),
        Action::Styling(StyleEdit::NumberHeadings(enabled)) => {
            let state = session.model().has_numbered_headings();
            state.is_some_and(|is_on| is_on != *enabled)
        }
        Action::Styling(StyleEdit::Remove(id)) => {
            let document = session.model();
            document.style(id).is_some() && document.style_lock(id).is_none()
        }
        Action::Listing(edit) => {
            let document = session.model();
            let first = document.ordered(session.selection()).0.paragraph;
            let first = document.paragraph(first).ok();
            first.is_some_and(|paragraph| match edit {
                ListEdit::Shift(_) => paragraph.list.is_some(),
                _ => document.is_numbered(paragraph),
            })
        }
        Action::Link(None) => session.model().link_at(session.selection()).is_some(),
        Action::OpenBand(index) => index.is_none() == session.model().open_band().is_some(),
        Action::InsertNumber(_) => session.model().open_band().is_some(),
        Action::Fields(FieldEdit::Refresh) => {
            let document = session.model();
            document.open_band().is_none() && document.has_fields()
        }
        Action::Fields(FieldEdit::Insert(_)) => true,
        Action::Fields(
            FieldEdit::Contents(_)
            | FieldEdit::CaptionList(_)
            | FieldEdit::Index(_)
            | FieldEdit::Bibliography,
        ) => session.model().can_insert_block(session.selection()),
        Action::Fields(_) => session.model().open_band().is_none(),
        Action::Note(NoteEdit::Insert(..))
        | Action::Comment(_)
        | Action::Control(_)
        | Action::NewControl(_)
        | Action::Mark(_) => session.model().open_band().is_none(),
        Action::Note(NoteEdit::SetText(_) | NoteEdit::Remove) => {
            session.model().note_at(session.selection()).is_some()
        }
        Action::Delete => !session.selection().is_caret(),
        Action::Chart(ChartAction::Add(_)) => true,
        Action::Figure(FigureAction::Change(_)) => {
            session.model().shape(session.selection()).is_some()
        }
        Action::Figure(_) => true,
        Action::Chart(_) => {
            let chart = session.model().chart(session.selection());
            chart.is_some_and(|chart| chart.source.is_some())
        }
        Action::Equation(..)
        | Action::InsertEquation(_)
        | Action::Link(Some(_))
        | Action::SelectAll
        | Action::ToggleTracking
        | Action::Bold
        | Action::Italic
        | Action::Underline
        | Action::Strike
        | Action::Size(_)
        | Action::Color(_)
        | Action::Font(_)
        | Action::TextStyle(_)
        | Action::Styling(_)
        | Action::Layout(_)
        | Action::PageRule(_, _)
        | Action::Align(_)
        | Action::List(_)
        | Action::Heading(_)
        | Action::Style(_) => true,
        _ => false,
    }
}

fn axis(line: Line) -> Axis {
    match line {
        Line::Rows => Axis::Rows,
        Line::Columns => Axis::Columns,
    }
}

/// Последнюю строку или столбец удалить нельзя.
fn can_remove(session: &WriterSession, axis: Axis) -> bool {
    let document = session.model();
    document
        .selected_lines(session.selection(), axis)
        .is_some_and(|(table, _, count)| count < document.tables[table].count(axis))
}

/// Без выделения оформление применяется к слову у курсора.
fn word(document: &Document, selection: Selection) -> Selection {
    if !selection.is_caret() {
        return selection;
    }
    let Ok(paragraph) = document.paragraph(selection.head.paragraph) else {
        return selection;
    };
    let range = ro_text::word_at(paragraph.text(), selection.head.offset);
    Selection::within(paragraph.id, range)
}

fn whole(document: &Document) -> Option<Selection> {
    let paragraphs = document.paragraphs();
    let (first, last) = (paragraphs.first()?, paragraphs.last()?);
    Some(Selection {
        anchor: Position::new(first.id, 0),
        head: Position::new(last.id, last.len()),
    })
}

fn alignment(align: Align) -> Alignment {
    match align {
        Align::Start => Alignment::Start,
        Align::Center => Alignment::Center,
        Align::End => Alignment::End,
        Align::Justify => Alignment::Justify,
    }
}

/// Оформление первого символа выделения или символа перед курсором.
fn format_at(document: &Document, selection: &Selection) -> TextFormat {
    let (start, _) = document.ordered(selection);
    let Ok(paragraph) = document.paragraph(start.paragraph) else {
        return TextFormat::default();
    };
    let direct = if selection.is_caret() {
        paragraph.content.format_before(start.offset)
    } else {
        paragraph.content.format_after(start.offset)
    };
    document.text_format(paragraph, &direct)
}

pub(super) fn state(session: &WriterSession) -> TextState {
    let document = session.model();
    let selection = session.selection();
    let format = format_at(document, selection);
    let paragraph = document
        .paragraph(document.ordered(selection).0.paragraph)
        .ok();
    let layout = paragraph.map(|paragraph| document.paragraph_format(paragraph));
    let mark = paragraph.and_then(|paragraph| paragraph.list.as_ref());
    let is_bullet = mark.is_some_and(|mark| {
        let level = document.numbering.level(&mark.list, mark.level);
        level.is_some_and(|level| level.style == ro_writer::NumberStyle::Bullet)
    });
    TextState {
        bold: format.bold == Some(true),
        italic: format.italic == Some(true),
        underline: format.underline == Some(true),
        strike: format.strike == Some(true),
        size: format.half_points.map(|half| f64::from(half) / 2.0),
        color: format.color,
        align: layout.map(|layout| match layout.alignment {
            Some(Alignment::Center) => Align::Center,
            Some(Alignment::End) => Align::End,
            Some(Alignment::Justify) => Align::Justify,
            _ => Align::Start,
        }),
        list: match (mark, is_bullet) {
            (None, _) => ListKind::None,
            (Some(_), true) => ListKind::Bullets,
            (Some(_), false) => ListKind::Numbers,
        },
        heading: paragraph
            .and_then(|paragraph| document.heading_level(paragraph))
            .unwrap_or(0),
        style: paragraph
            .and_then(|paragraph| document.style_of(paragraph))
            .map(|style| style.id.clone()),
        font: format.font,
    }
}
