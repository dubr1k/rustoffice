//! Абзацы DOCX. Адрес — `p12` или `p12:p20`.

use std::ops::Range;

use ro_documents::DocumentKind;
use ro_i18n::{Language, Phrase};
use ro_writer::{
    Alignment, Document, EditError, FormatChange, ListPreset, Operation, Paragraph, ParagraphId,
    Place, Position, Selection, StyleKind, WriterTransaction,
};
use serde_json::{Map, json};

use super::{choose, message, occurrences, unsuitable};
use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{
    Change, CommandError, Edit, ErrorCode, Formatting, Item, ListStyle, Overview, TextAlign,
};

fn parse_id(text: &str) -> Option<ParagraphId> {
    ParagraphId::parse(text.trim())
}

pub(super) fn span(document: &Document, at: &str) -> Result<Range<usize>, CommandError> {
    let (first, last) = at.split_once(':').unwrap_or((at, at));
    let index = |text: &str| parse_id(text).and_then(|id| document.index_of(id).ok());
    match (index(first), index(last)) {
        (Some(first), Some(last)) if first <= last => Ok(first..last + 1),
        _ => Err(CommandError::unknown_address(at)),
    }
}

pub(super) fn single(document: &Document, at: &str) -> Result<ParagraphId, CommandError> {
    parse_id(at)
        .filter(|id| document.index_of(*id).is_ok())
        .ok_or_else(|| CommandError::unknown_address(at))
}

fn is_inside(document: &Document, scope: &str, at: &str) -> bool {
    match (span(document, scope), span(document, at)) {
        (Ok(scope), Ok(at)) => scope.start <= at.start && at.end <= scope.end,
        _ => false,
    }
}

fn describe(document: &Document, paragraph: &Paragraph, language: Language) -> Item {
    let style = document.style_of(paragraph);
    let look = document.paragraph_format(paragraph);
    let own = &paragraph.format;
    let mode = |value: Option<i32>, auto: Option<bool>| match (value, auto) {
        (_, Some(true)) => Some("auto"),
        (None, None) => Some("inherit"),
        _ => None,
    };
    let mut item = Item::new(
        paragraph.id.to_string(),
        "paragraph",
        paragraph.current_text(),
    )
    .maybe(
        "style",
        style.map(|style| style.display_name(language).into_owned()),
    )
    .maybe("heading", document.heading_level(paragraph))
    .maybe(
        "list",
        paragraph.list.as_ref().map(|mark| mark.label.clone()),
    )
    .maybe(
        "list_level",
        paragraph.list.as_ref().map(|mark| mark.level + 1),
    )
    .maybe("before_mode", mode(own.space_before, own.auto_before))
    .maybe("after_mode", mode(own.space_after, own.auto_after))
    .maybe(
        "before",
        own.space_before
            .filter(|_| own.auto_before != Some(true))
            .map(|n| f64::from(n) / 20.0),
    )
    .maybe(
        "after",
        own.space_after
            .filter(|_| own.auto_after != Some(true))
            .map(|n| f64::from(n) / 20.0),
    )
    .maybe("tabs", super::writer_layout::tabs(&look));
    if let Some(start) = document.break_after(paragraph.id) {
        item = item
            .with(
                "section_continuous",
                start == ro_writer::SectionStart::Continuous,
            )
            .with("section_break", super::writer_section::name(start));
    }
    if let Place::Cell { table, row, column } = paragraph.place {
        let mut cell = json!({"table": table + 1, "row": row + 1, "column": column + 1});
        if let Some(table) = document.tables.get(table as usize) {
            if let Some((rows, columns)) = table.spans.get(&(row, column)) {
                cell["rows"] = json!(rows);
                cell["columns"] = json!(columns);
            }
            if row < table.heading_rows() {
                cell["header"] = json!(true);
            }
            if let Place::Cell { table, row, column } = table.place {
                cell["inside"] = json!({"table": table + 1, "row": row + 1, "column": column + 1});
            }
            if !table.border_overrides && table.borders.side(ro_writer::BorderSide::Top).is_some() {
                item = item.with("table_border_styles", super::writer_table::styles(table));
            }
            if !table.border_overrides
                && let Some(visible) = table.borders.visible()
            {
                item = item.with("table_borders", visible);
            } else if !table.border_overrides
                && let ro_writer::TableBorders::Mixed(values) = table.borders
            {
                let sides = crate::edit::BORDER_SIDES
                    .into_iter()
                    .zip(values)
                    .map(|(name, v)| (name.to_owned(), json!(v)))
                    .collect::<serde_json::Map<_, _>>();
                item = item.with("table_border_sides", serde_json::Value::Object(sides));
            }
        }
        item = item.with("cell", cell);
    }
    let mut offset = 0;
    let mut links: Vec<(String, String)> = Vec::new();
    let mut styles: Vec<(&str, String)> = Vec::new();
    for run in paragraph.content.runs() {
        let text = &paragraph.text()[offset..offset + run.len];
        offset += run.len;
        if let Some(link) = &run.format.link {
            let text = text.replace(ro_writer::OBJECT, "");
            match links.last_mut() {
                Some((url, known)) if *url == link.target => known.push_str(&text),
                _ => links.push((link.target.clone(), text)),
            }
        }
        if let Some(style) = &run.format.style {
            let text = text.replace(ro_writer::OBJECT, "");
            match styles.last_mut() {
                Some((known, last)) if *known == style => last.push_str(&text),
                _ => styles.push((style, text)),
            }
        }
    }
    let objects: Vec<_> = paragraph
        .content
        .objects()
        .iter()
        .map(|object| object.label.clone())
        .collect();
    let equations: Vec<_> = document
        .equations(paragraph.id)
        .map(|(_, object)| match &object.equation {
            Some(equation) => json!({"latex": equation.to_string()}),
            None => json!({"text": object.label, "read_only": true}),
        })
        .collect();
    let wrap = document
        .image_wrap(&Selection::within(paragraph.id, 0..0))
        .map(super::writer_shape::wrap_name);
    let chart = super::writer_chart::describe(document, &Selection::within(paragraph.id, 0..0));
    let look = document.picture_look(&Selection::within(paragraph.id, 0..0));
    let look = look.unwrap_or_default();
    let crop = look.shown_crop().map(|side| f64::from(side) / 1000.0);
    let links: Vec<_> = links
        .iter()
        .map(|(url, text)| json!({"text": text, "url": url}))
        .collect();
    let styles: Vec<_> = styles
        .iter()
        .filter(|(_, text)| !text.is_empty())
        .filter_map(|(id, text)| {
            let name = document.style(id)?.display_name(language).into_owned();
            Some(json!({"text": text, "style": name}))
        })
        .collect();
    item.maybe("image_wrap", wrap)
        .maybe("chart", chart)
        .maybe(
            "shapes",
            super::writer_shape::describe(document, paragraph.id),
        )
        .maybe(
            "image_correction",
            (look.correction != Default::default()).then(|| look.correction.percent()),
        )
        .maybe("image_crop", (crop != [0.0; 4]).then_some(crop))
        .maybe(
            "image_rotation",
            (look.rotation != 0).then(|| look.rotation as f64 / 60_000.0),
        )
        .maybe("text_styles", (!styles.is_empty()).then_some(styles))
        .maybe("notes", super::writer_note::describe(document, paragraph))
        .maybe("comments", super::writer_comment::addresses(paragraph))
        .maybe("fields", super::writer_field::describe(paragraph))
        .maybe("bookmarks", super::writer_field::bookmarks(paragraph))
        .maybe("controls", super::writer_control::addresses(paragraph))
        .maybe("links", (!links.is_empty()).then_some(links))
        .maybe("revisions", super::writer_review::describe(paragraph))
        .maybe("equations", (!equations.is_empty()).then_some(equations))
        .maybe("objects", (!objects.is_empty()).then_some(objects))
}

impl Surface for Document {
    fn doubts(&self, _: &Self, edit: &Edit, change: &Change, language: Language) -> Vec<String> {
        if matches!(edit, Edit::SetSource(_)) && change.at.starts_with("source:") {
            let prefix = language.pick("Ссылка без обновления", "Citation kept unchanged");
            self.citation_warnings(language)
                .into_iter()
                .map(|place| format!("{prefix} — {place}"))
                .collect()
        } else {
            Vec::new()
        }
    }

    fn program(&self) -> Option<ro_macros::Program> {
        Some(ro_macros::Program::Word)
    }

    fn project(&self) -> Option<&std::sync::Arc<ro_macros::Project>> {
        self.macros.as_ref()
    }

    fn set_project(
        &self,
        project: Option<std::sync::Arc<ro_macros::Project>>,
    ) -> Option<Self::Operation> {
        Some(ro_writer::Operation::SetMacros(project))
    }

    fn visit(&self, language: Language, sink: &mut dyn FnMut(Item) -> bool) {
        for paragraph in self.paragraphs() {
            if !sink(describe(self, paragraph, language)) {
                return;
            }
        }
    }

    fn select(
        &self,
        at: &str,
        language: Language,
        sink: &mut dyn FnMut(Item) -> bool,
    ) -> Result<(), CommandError> {
        if let Some(styles) = super::writer_style::select(self, at) {
            for style in styles? {
                if !sink(super::writer_style::describe(self, style, language)) {
                    break;
                }
            }
            return Ok(());
        }
        if let Some(controls) = super::writer_control::select(self, at) {
            for control in controls? {
                if !sink(super::writer_control::describe(&control)) {
                    break;
                }
            }
            return Ok(());
        }
        if let Some(sources) = super::writer_source::select(self, at) {
            for source in sources? {
                if !sink(super::writer_source::describe(source)) {
                    break;
                }
            }
            return Ok(());
        }
        if let Some(id) = super::writer_comment::find(self, at) {
            let item = super::writer_comment::describe(self, id, &self.comment_ranges());
            sink(item.ok_or_else(|| CommandError::unknown_address(at))?);
            return Ok(());
        }
        if let Some(done) = super::writer_band::select(self, at, language, sink) {
            return done;
        }
        for paragraph in &self.paragraphs()[span(self, at)?] {
            if !sink(describe(self, paragraph, language)) {
                break;
            }
        }
        Ok(())
    }

    fn selected(&self, selection: &Selection) -> Vec<String> {
        let ends = [selection.anchor.paragraph, selection.head.paragraph];
        let index = |id| self.index_of(id).ok();
        let (Some(a), Some(b)) = (index(ends[0]), index(ends[1])) else {
            return Vec::new();
        };
        if let Some(prefix) = super::writer_band::prefix(self) {
            let own = self.paragraphs()[a.min(b)..=a.max(b)].iter();
            return own.map(|own| format!("{prefix}{}", own.id)).collect();
        }
        let id = |index: usize| self.paragraphs()[index].id;
        vec![match a == b {
            true => id(a).to_string(),
            false => format!("{}:{}", id(a.min(b)), id(a.max(b))),
        }]
    }

    fn place(&self, at: &str) -> Option<Selection> {
        let own = self.paragraphs().get(span(self, at).ok()?)?;
        let (first, last) = (own.first()?, own.last()?);
        Some(Selection {
            anchor: Position::new(first.id, 0),
            head: Position::new(last.id, last.text().len()),
        })
    }

    fn covers(&self, scope: &str, edit: &Edit) -> bool {
        if let Some(known) = super::writer_band::covers(self, scope, edit) {
            return known;
        }
        if let Some(table) = super::writer_table::paragraphs(self, edit) {
            return span(self, scope)
                .is_ok_and(|scope| scope.start <= table.start && table.end <= scope.end);
        }
        if let Edit::SetFootnote { note, .. } = edit {
            return super::writer_note::covers(self, scope, note);
        }
        if let Edit::ReplyComment { at, .. }
        | Edit::ResolveComment { at, .. }
        | Edit::SetText { at, .. }
        | Edit::Delete { at } = edit
            && let Some(id) = super::writer_comment::find(self, at)
        {
            return super::writer_comment::covers(self, scope, id);
        }
        if let Edit::InsertChart(fields) | Edit::SetChart(fields) = edit {
            return is_inside(self, scope, &fields.at);
        }
        let shape = match edit {
            Edit::InsertShape(fields) | Edit::SetShape(fields) => Some(&fields.at),
            Edit::SetShapeEffects(wanted) => Some(&wanted.at),
            Edit::Delete { at } => Some(at).filter(|at| super::writer_shape::is_address(at)),
            _ => None,
        };
        if let Some(at) = shape {
            return is_inside(self, scope, super::writer_shape::paragraph(at));
        }
        let (Edit::SetText { at, .. }
        | Edit::ReplacePicture {at,..}
        | Edit::InsertPicture { at, .. }
        | Edit::InsertAfter { at, .. }
        | Edit::AddTable { at, .. }
        | Edit::Delete { at }
        | Edit::SetStyle { at, .. }
        | Edit::SetEquation { at, .. }
        | Edit::InsertEquation { at, .. }
        | Edit::SetLink { at, .. }
        // Новое начало нумерации меняет и следующие пункты.
        | Edit::SetList {
            at,
            start: None,
            continues: false,
            ..
        }
        | Edit::AddFootnote { at, .. }
        | Edit::InsertField { at, .. }
        | Edit::AddComment { at, .. }
        | Edit::AddPageNumber { at, .. }
        | Edit::Format(Formatting { at, .. })
        | Edit::ReplaceText { at: Some(at), .. }) = edit
        else {
            return false;
        };
        is_inside(self, scope, at)
    }

    fn overview(&self, language: Language) -> Overview {
        let mut counts = Map::new();
        counts.insert("paragraphs".into(), self.paragraphs().len().into());
        counts.insert("tables".into(), self.tables.len().into());
        counts.insert("notes".into(), self.notes.len().into());
        counts.insert("revisions".into(), self.revisions().len().into());
        if self.tracks_changes {
            counts.insert("tracks_changes".into(), 1.into());
        }
        counts.insert("styles".into(), self.styles.len().into());
        counts.insert("comments".into(), self.comments.len().into());
        let controls = self.controls().len();
        if controls > 0 {
            counts.insert("controls".into(), controls.into());
        }
        if !self.sources.items.is_empty() {
            counts.insert("sources".into(), self.sources.items.len().into());
        }
        let headings = self
            .paragraphs()
            .iter()
            .filter(|paragraph| self.heading_level(paragraph).is_some())
            .map(|paragraph| describe(self, paragraph, language));
        let ranges = self.comment_ranges();
        let comments = self.comments.iter();
        let comments = comments.filter_map(|comment| {
            super::writer_comment::describe(self, comment.thread.id(), &ranges)
        });
        Overview {
            counts,
            outline: super::writer_protection::describe(self)
                .into_iter()
                .chain(super::writer_section::describe(self))
                .chain(super::writer_band::describe(self))
                .chain(headings)
                .chain(comments)
                .collect(),
        }
    }

    fn edit(
        scratch: &mut Scratch<Self>,
        edit: &Edit,
        language: Language,
    ) -> Result<Vec<Change>, CommandError> {
        super::writer_review::prepare(scratch);
        if let Edit::ReplyComment { at, .. }
        | Edit::ResolveComment { at, .. }
        | Edit::SetText { at, .. }
        | Edit::Delete { at } = edit
        {
            match super::writer_comment::find(scratch.model(), at) {
                Some(id) => {
                    return super::writer_comment::change(scratch, at, id, edit, language);
                }
                None if matches!(
                    edit,
                    Edit::ReplyComment { .. } | Edit::ResolveComment { .. }
                ) =>
                {
                    return Err(CommandError::unknown_address(at));
                }
                None => {}
            }
        }
        match edit {
            Edit::ReplaceText {
                at,
                find,
                with,
                occurrence,
            } => replace(scratch, at.as_deref(), find, with, *occurrence),
            Edit::SetText { at, text } => {
                let id = single(scratch.model(), at)?;
                change(scratch, id, |document| {
                    let text = single_line(text)?;
                    let paragraph = document.paragraph(id).map_err(|e| message(&e))?;
                    // Совпадающее начало и конец сохраняют своё оформление.
                    let (range, with) = difference(&paragraph.current(), text);
                    let start = paragraph.full_offset(range.start);
                    let range = start..paragraph.full_offset(range.end).max(start);
                    super::writer_equation::check_kept(paragraph, &range)?;
                    let edit = document.replace_range(id, range, with);
                    edit.map_err(|e| message(&e))
                })
            }
            Edit::ReplacePicture {
                at,
                image,
                occurrence,
                fit,
                picture,
            } => {
                let id = single(scratch.model(), at)?;
                let p = picture
                    .as_ref()
                    .ok_or_else(|| message(&EditError::UnsupportedPicture))?;
                let doc = scratch.model();
                let para = doc.paragraph(id).map_err(|e| message(&e))?;
                let objects = para.content.objects();
                let mut pictures = para
                    .text()
                    .match_indices(ro_writer::OBJECT)
                    .zip(objects)
                    .filter(|(_, o)| o.kind == ro_writer::ObjectKind::Image);
                let found = match occurrence {
                    Some(n) => n.checked_sub(1).and_then(|i| pictures.nth(i)),
                    None => pictures.next().filter(|_| pictures.next().is_none()),
                };
                let ((offset, mark), obj) = found.ok_or_else(|| {
                    CommandError::invalid(&Phrase::new(
                        "Укажите номер рисунка в абзаце от единицы",
                        "Specify the one-based picture index within the paragraph",
                    ))
                })?;
                let selected = Selection::within(id, offset..offset + mark.len());
                let before = obj.label.clone();
                let edit = doc
                    .replace_picture(
                        &selected,
                        p.data.clone(),
                        ro_documents::stored_pixels(p),
                        *fit,
                    )
                    .map_err(|e| message(&e))?;
                scratch.commit(edit)?;
                Ok(vec![Change {
                    at: at.clone(),
                    before,
                    after: image.clone(),
                    ..Change::default()
                }])
            }
            Edit::InsertPicture {
                at, picture, text, ..
            } => {
                let id = single(scratch.model(), at)?;
                let p = picture
                    .as_ref()
                    .ok_or_else(|| message(&EditError::UnsupportedPicture))?;
                change(scratch, id, |doc| {
                    let end = doc.paragraph(id).map_err(|e| message(&e))?.text().len();
                    doc.insert_picture(
                        Position::new(id, end),
                        p.data.clone(),
                        (p.width, p.height),
                        p.orientation,
                        text,
                    )
                    .map_err(|e| message(&e))
                })
            }
            Edit::InsertChart(fields) => super::writer_chart::insert(scratch, fields, language),
            Edit::SetChart(fields) => super::writer_chart::change(scratch, fields, language),
            Edit::InsertShape(fields) => super::writer_shape::insert(scratch, fields, language),
            Edit::SetShape(_) | Edit::SetShapeEffects(_) => {
                super::writer_shape::change(scratch, edit, language)
            }
            Edit::Delete { at } if super::writer_shape::is_address(at) => {
                super::writer_shape::change(scratch, edit, language)
            }
            Edit::InsertAfter { at, text, style } => insert(scratch, at, text, style.as_deref()),
            Edit::Delete { at } if super::writer_table::number(at).is_some() => {
                super::writer_table::remove(scratch, at)
            }
            Edit::AddTable { at, values, rect } => {
                let id = single(scratch.model(), at)?;
                super::writer_table::add(scratch, id, values, rect.is_some(), language)
            }
            Edit::Delete { at } => delete(scratch, at),
            Edit::SetStyle { at, style, find } => {
                set_style(scratch, at, style, find.as_deref(), language)
            }
            Edit::AddStyle(settings) => super::writer_style::add(scratch, settings),
            Edit::EditStyle(settings) => super::writer_style::edit(scratch, settings, language),
            Edit::DeleteStyle { style } => super::writer_style::remove(scratch, style, language),
            Edit::NumberHeadings { enabled } => super::writer_style::number(scratch, *enabled),
            Edit::Format(formatting) => format(scratch, formatting, language),
            Edit::SetEquation { at, latex, number } => {
                super::writer_equation::set(scratch, at, latex, *number)
            }
            Edit::InsertEquation { at, latex, find } => {
                super::writer_equation::insert(scratch, at, latex, find.as_deref())
            }
            Edit::SetList {
                at,
                kind,
                level,
                start,
                continues,
            } => {
                let change = super::writer_list::ListChange {
                    kind: *kind,
                    level: *level,
                    start: *start,
                    continues: *continues,
                };
                super::writer_list::set(scratch, at, change)
            }
            Edit::SetLink { tip: Some(_), .. } => Err(CommandError::invalid(&Phrase::new(
                "подсказка tip есть только у ссылок в книге",
                "only links of a workbook have a tip",
            ))),
            Edit::SetLink { at, find, url, .. } => {
                let id = single(scratch.model(), at)?;
                let range = part(scratch.model(), id, find.as_deref())?;
                change(scratch, id, |document| {
                    let place = Selection::within(id, range);
                    let edit = document.set_link(&place, url.as_deref());
                    edit.map_err(|e| message(&e))
                })
            }
            Edit::InsertField { at, find, code } => {
                super::writer_field::insert(scratch, at, find.as_deref(), code)
            }
            Edit::InsertContents { at, levels, label } => {
                super::writer_field::contents(scratch, at, *levels, label.as_deref())
            }
            Edit::InsertCaption {
                at,
                label,
                text,
                above,
            } => {
                super::writer_field::caption(scratch, at, label.as_deref(), text.as_deref(), *above)
            }
            Edit::InsertReference { at, find, to, show } => {
                super::writer_field::reference(scratch, at, find.as_deref(), to, *show)
            }
            Edit::MarkIndexEntry {
                at,
                find,
                entry,
                everywhere,
            } => super::writer_field::index_mark(
                scratch,
                at,
                find.as_deref(),
                entry.as_deref(),
                *everywhere,
            ),
            Edit::InsertIndex { at, columns } => super::writer_field::index(scratch, at, *columns),
            Edit::InsertControl(fields) => super::writer_control::insert(scratch, fields),
            Edit::SetControl(fields) => super::writer_control::set(scratch, fields),
            Edit::FillField { at, value } => super::writer_control::fill(scratch, at, value),
            Edit::SetSource(fields) => super::writer_source::set(scratch, fields),
            Edit::InsertCitation {
                at,
                find,
                source,
                pages,
                note,
            } => super::writer_source::cite(
                scratch,
                at,
                find.as_deref(),
                source,
                pages.as_deref(),
                *note,
            ),
            Edit::InsertBibliography {
                at,
                style,
                cited_only,
            } => super::writer_source::list(scratch, at.as_deref(), *style, *cited_only),
            Edit::UpdateFields {} => super::writer_field::update(scratch),
            Edit::SetAnchor { name, at, find } => {
                super::writer_field::anchor(scratch, name, at.as_deref(), find.as_deref())
            }
            Edit::AddFootnote {
                at,
                text,
                find,
                endnote,
            } => {
                let id = single(scratch.model(), at)?;
                let end = part(scratch.model(), id, find.as_deref())?.end;
                super::writer_note::add(scratch, Position::new(id, end), text, *endnote)
            }
            Edit::AddComment {
                at,
                find,
                text,
                author,
            } => super::writer_comment::add(scratch, at, find.as_deref(), text, author.as_ref()),
            Edit::EditBand { at, edits } => super::writer_band::edit(scratch, at, edits, language),
            Edit::AddPageNumber { at, total } => {
                let id = single(scratch.model(), at)?;
                super::writer_band::number(scratch, id, *total)
            }
            Edit::SetFootnote { note, text } => {
                super::writer_note::set(scratch, note, text.as_deref())
            }
            Edit::TrackChanges { enabled, author } => {
                super::writer_review::track(scratch, *enabled, author.as_deref(), language)
            }
            Edit::Protect { mode, password } => {
                let password = password.as_deref().unwrap_or_default();
                super::writer_protection::protect(scratch, *mode, password, language)
            }
            Edit::Unprotect { password } => {
                let password = password.as_deref().unwrap_or_default();
                super::writer_protection::unprotect(scratch, password, language)
            }
            Edit::ResolveRevision {
                id,
                at,
                author,
                accept,
            } => {
                let scope = (id.as_deref(), at.as_deref(), author.as_deref());
                super::writer_review::resolve(scratch, scope, *accept)
            }
            Edit::InsertRows { .. }
            | Edit::DeleteRows { .. }
            | Edit::InsertColumns { .. }
            | Edit::DeleteColumns { .. } => super::writer_table::edit(scratch, edit, language),
            Edit::AlignTableCells {
                at,
                to,
                horizontal,
                vertical,
            } => super::writer_table::align(scratch, at, to.as_deref(), *horizontal, *vertical),
            Edit::SetTableBorders {
                at,
                visible,
                side,
                color,
                width_pt,
            } => super::writer_table::borders(
                scratch,
                at,
                *visible,
                side.as_deref(),
                color.as_deref(),
                *width_pt,
                language,
            ),
            Edit::SetHeaderRows { at, rows } => {
                super::writer_table::headings(scratch, at, *rows, language)
            }
            Edit::MergeCells { discard: true, .. } => Err(super::no_discard()),
            Edit::MergeCells { at, to, .. } => super::writer_table::merge(scratch, at, to),
            Edit::SplitCell { at } => super::writer_table::split(scratch, at, language),
            other => Err(unsuitable(other, DocumentKind::Writer.name())),
        }
    }
}

/// Вхождения текста, который не удалён исправлением.
fn found(paragraph: &Paragraph, needle: &str) -> Vec<Range<usize>> {
    let mut found = occurrences(paragraph.text(), needle);
    found.retain(|range| !paragraph.is_struck(range));
    found
}

/// Место части абзаца. Без `find` это весь абзац.
pub(super) fn part(
    document: &Document,
    id: ParagraphId,
    find: Option<&str>,
) -> Result<Range<usize>, CommandError> {
    let paragraph = document.paragraph(id).map_err(|e| message(&e))?;
    match find {
        None => Ok(0..paragraph.len()),
        Some(find) => choose(&found(paragraph, find), None, |range| {
            format!("{id}+{}", range.start)
        }),
    }
}

fn single_line(text: &str) -> Result<&str, CommandError> {
    if text.contains(['\n', '\r']) {
        return Err(CommandError::invalid(&Phrase::new(
            "новый абзац добавляет операция insert_after",
            "use insert_after to add a paragraph",
        )));
    }
    Ok(text)
}

/// Самый короткий отрезок, замена которого превращает старый текст в новый.
fn difference<'a>(old: &str, new: &'a str) -> (Range<usize>, &'a str) {
    let same = |pairs: &mut dyn Iterator<Item = (char, char)>| -> usize {
        pairs
            .take_while(|(old, new)| old == new)
            .map(|(old, _)| old.len_utf8())
            .sum()
    };
    let start = same(&mut old.chars().zip(new.chars()));
    let (old, new) = (&old[start..], &new[start..]);
    let end = same(&mut old.chars().rev().zip(new.chars().rev()));
    (start..start + old.len() - end, &new[..new.len() - end])
}

/// Выполняет правку одного абзаца и записывает его текст до и после.
pub(super) fn change(
    scratch: &mut Scratch<Document>,
    id: ParagraphId,
    edit: impl FnOnce(&Document) -> Result<WriterTransaction, CommandError>,
) -> Result<Vec<Change>, CommandError> {
    let text = |document: &Document| {
        document
            .paragraph(id)
            .map(Paragraph::current_text)
            .unwrap_or_default()
    };
    let before = text(scratch.model());
    let edit = edit(scratch.model())?;
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: id.to_string(),
        before,
        after: text(scratch.model()),
        ..Change::default()
    }])
}

/// Правка, затронувшая неизвестное заранее число абзацев.
pub(super) fn whole(
    scratch: &mut Scratch<Document>,
    edit: WriterTransaction,
) -> Result<Vec<Change>, CommandError> {
    let before: Vec<Paragraph> = scratch.model().paragraphs().to_vec();
    scratch.commit(edit)?;
    let changed = before.iter().filter_map(|old| {
        let new = scratch.model().paragraph(old.id).ok();
        let is_same = |new: &Paragraph| new.content == old.content && new.mark == old.mark;
        // Абзаца может не стать: он соединился с соседним.
        (!new.is_some_and(is_same)).then(|| Change {
            at: old.id.to_string(),
            before: old.current_text(),
            after: new.map(Paragraph::current_text).unwrap_or_default(),
            ..Change::default()
        })
    });
    Ok(changed.collect())
}

fn replace(
    scratch: &mut Scratch<Document>,
    at: Option<&str>,
    find: &str,
    with: &str,
    occurrence: Option<usize>,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let range = match at {
        Some(at) => span(document, at)?,
        None => 0..document.paragraphs().len(),
    };
    let found: Vec<(ParagraphId, Range<usize>)> = document.paragraphs()[range]
        .iter()
        .flat_map(|paragraph| {
            let places = found(paragraph, find);
            places.into_iter().map(|range| (paragraph.id, range))
        })
        .collect();
    let (id, range) = choose(&found, occurrence, |(id, _)| id.to_string())?;
    let with = single_line(with)?;
    change(scratch, id, |document| {
        document
            .replace_range(id, range, with)
            .map_err(|e| message(&e))
    })
}

/// Стиль абзаца по имени или идентификатору.
fn find_style(document: &Document, name: &str) -> Result<String, CommandError> {
    let style = super::writer_style::find(document, name)?;
    if style.kind == StyleKind::Character {
        return Err(CommandError::invalid(&Phrase::new(
            "это стиль символов, назначьте его операцией set_style",
            "this is a character style, apply it with set_style",
        )));
    }
    Ok(style.id.clone())
}

fn set_style(
    scratch: &mut Scratch<Document>,
    at: &str,
    name: &str,
    find: Option<&str>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let range = span(scratch.model(), at)?;
    let found = super::writer_style::find(scratch.model(), name);
    let missing = ro_writer::Style::heading_of_any_name(name).filter(|_| found.is_err());
    if let Some(level) = missing.filter(|_| find.is_none()) {
        return set_heading(scratch, range, level, language);
    }
    let style = match found {
        // `none` убирает символьный стиль, а абзацу возвращает обычный.
        Err(_) if name.eq_ignore_ascii_case("none") => None,
        found => Some(found?),
    };
    let is_character = style.is_some_and(|style| style.kind == StyleKind::Character);
    let title = style.map(|style| style.display_name(language).into_owned());
    let style = style.map(|style| style.id.clone());
    if is_character || (style.is_none() && find.is_some()) {
        let mut changes = Vec::new();
        for index in range {
            let id = scratch.model().paragraphs()[index].id;
            let place = Selection::within(id, part(scratch.model(), id, find)?);
            let text = scratch.model().selected_text(&place);
            let change = FormatChange::Style(style.clone());
            let edit = scratch.model().set_format(&place, change);
            scratch.commit(edit.map_err(|e| message(&e))?)?;
            changes.push(Change {
                at: id.to_string(),
                before: text,
                after: title.clone().unwrap_or_default(),
                ..Change::default()
            });
        }
        return Ok(changes);
    }
    if find.is_some() {
        return Err(CommandError::invalid(&Phrase::new(
            "find подходит только стилю символов",
            "find only works with a character style",
        )));
    }
    let mut changes = Vec::new();
    for index in range {
        let id = scratch.model().paragraphs()[index].id;
        let name = |document: &Document| {
            let style = document
                .paragraph(id)
                .ok()
                .and_then(|p| document.style_of(p));
            style.map(|style| style.display_name(language).into_owned())
        };
        let before = name(scratch.model()).unwrap_or_default();
        let selection = Selection::caret(Position::new(id, 0));
        let edit = scratch.model().set_style(&selection, style.as_deref());
        scratch.commit(edit.map_err(|e| message(&e))?)?;
        changes.push(Change {
            at: id.to_string(),
            before,
            after: name(scratch.model()).unwrap_or_default(),
            ..Change::default()
        });
    }
    Ok(changes)
}

/// Заголовок, стиля которого в файле ещё нет.
fn set_heading(
    scratch: &mut Scratch<Document>,
    range: std::ops::Range<usize>,
    level: u8,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let mut changes = Vec::new();
    for index in range {
        let document = scratch.model();
        let paragraph = &document.paragraphs()[index];
        let id = paragraph.id;
        let before = document.style_of(paragraph);
        let before = before.map(|style| style.display_name(language).into_owned());
        let selection = Selection::caret(Position::new(id, 0));
        let edit = document.set_heading(&selection, level);
        scratch.commit(edit.map_err(|e| message(&e))?)?;
        changes.push(Change {
            at: id.to_string(),
            before: before.unwrap_or_default(),
            after: ro_writer::Style::heading_name(level, language),
            ..Change::default()
        });
    }
    Ok(changes)
}

fn insert(
    scratch: &mut Scratch<Document>,
    at: &str,
    text: &str,
    style: Option<&str>,
) -> Result<Vec<Change>, CommandError> {
    let id = single(scratch.model(), at)?;
    let style = style
        .map(|style| find_style(scratch.model(), style))
        .transpose()?;
    let index = scratch.model().index_of(id).map_err(|e| message(&e))?;
    let end = Position::new(id, scratch.model().paragraphs()[index].len());
    let count = scratch.model().paragraphs().len();
    let edit = scratch
        .model()
        .insert_text(&Selection::caret(end), &format!("\n{text}"));
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    let added = scratch.model().paragraphs().len() - count;
    let ids: Vec<ParagraphId> = scratch.model().paragraphs()[index + 1..][..added]
        .iter()
        .map(|paragraph| paragraph.id)
        .collect();
    if let (Some(style), Some(first), Some(last)) = (style, ids.first(), ids.last()) {
        let selection = Selection {
            anchor: Position::new(*first, 0),
            head: Position::new(*last, 0),
        };
        let edit = scratch.model().set_style(&selection, Some(&style));
        scratch.commit(edit.map_err(|e| message(&e))?)?;
    }
    let text = |id: &ParagraphId| {
        let paragraph = scratch.model().paragraph(*id);
        paragraph.map(Paragraph::current_text).unwrap_or_default()
    };
    Ok(ids
        .iter()
        .map(|id| Change {
            at: id.to_string(),
            before: String::new(),
            after: text(id),
            ..Change::default()
        })
        .collect())
}

fn delete(scratch: &mut Scratch<Document>, at: &str) -> Result<Vec<Change>, CommandError> {
    if let Some(id) = super::writer_control::number(at) {
        return super::writer_control::remove(scratch, id);
    }
    if let Some(tag) = super::writer_source::tag(at) {
        return super::writer_source::remove(scratch, tag);
    }
    let range = span(scratch.model(), at)?;
    if scratch.model().tracks_changes {
        return strike(scratch, range);
    }
    let removed = scratch.model().paragraphs()[range].to_vec();
    if let (Some(first), Some(last)) = (removed.first(), removed.last()) {
        let (start, end) = (
            Position::new(first.id, 0),
            Position::new(last.id, last.len()),
        );
        let whole = scratch.model().check_field_edges(start, end);
        whole.map_err(|error| CommandError::new(ErrorCode::Unsupported, &error))?;
    }
    // Содержимое удаляется первым: так модель проверяет защищённые объекты.
    let mut operations = Vec::new();
    for paragraph in &removed {
        let objects = paragraph.content.objects();
        if let Some(object) = objects.iter().find(|object| !object.is_removable()) {
            let what = object.label.clone();
            let error = ro_writer::EditError::ProtectedObject { what };
            return Err(CommandError::new(ErrorCode::Unsupported, &error));
        }
        operations.push(Operation::Remove {
            paragraph: paragraph.id,
        });
    }
    let label = Phrase::new("Удаление", "Delete");
    scratch.commit(WriterTransaction::new(label, operations))?;
    Ok(removed
        .iter()
        .map(|paragraph| Change {
            at: paragraph.id.to_string(),
            before: paragraph.current_text(),
            after: String::new(),
            ..Change::default()
        })
        .collect())
}

/// Помечает абзацы удалёнными вместе с их концом.
fn strike(
    scratch: &mut Scratch<Document>,
    range: Range<usize>,
) -> Result<Vec<Change>, CommandError> {
    let paragraphs = scratch.model().paragraphs();
    let (first, last) = (&paragraphs[range.start], &paragraphs[range.end - 1]);
    let next = paragraphs
        .get(range.end)
        .filter(|next| next.place == last.place);
    let selection = Selection {
        anchor: Position::new(first.id, 0),
        head: match next {
            Some(next) => Position::new(next.id, 0),
            None => Position::new(last.id, last.len()),
        },
    };
    let removed = paragraphs[range].iter().map(|paragraph| Change {
        at: paragraph.id.to_string(),
        before: paragraph.current_text(),
        after: String::new(),
        ..Change::default()
    });
    let removed = removed.collect();
    let edit = scratch.model().delete_selection(&selection);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(removed)
}

fn format(
    scratch: &mut Scratch<Document>,
    formatting: &Formatting,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    formatting.check(DocumentKind::Writer)?;
    let Formatting { at, find, .. } = formatting;
    let range = span(scratch.model(), at)?;
    let paragraphs = &scratch.model().paragraphs()[range];
    let first = paragraphs[0].id;
    let last = &paragraphs[paragraphs.len() - 1];
    let selection = match find {
        None => Selection {
            anchor: Position::new(first, 0),
            head: Position::new(last.id, last.len()),
        },
        Some(find) => {
            let found = found(&paragraphs[0], find);
            let range = choose(&found, None, |range| format!("{first}+{}", range.start))?;
            Selection::within(first, range)
        }
    };
    let size = formatting.size(1638.0)?;
    let changes = [
        formatting.bold.map(FormatChange::Bold),
        formatting.italic.map(FormatChange::Italic),
        formatting.underline.map(FormatChange::Underline),
        formatting.strike.map(FormatChange::Strike),
        size.map(|size| FormatChange::HalfPoints((size * 2.0).round() as u16)),
        formatting.color()?.map(FormatChange::Color),
        formatting.font.clone().map(FormatChange::Font),
    ];
    let scratch_page = scratch.model().section_at(selection.head.paragraph).page;
    let mut commit = |edit: &dyn Fn(&Document) -> Result<WriterTransaction, EditError>| {
        let edit = edit(scratch.model()).map_err(|e| message(&e))?;
        scratch.commit(edit)
    };
    for change in changes.into_iter().flatten() {
        commit(&|document| document.set_format(&selection, change.clone()))?;
    }
    if formatting.layout.is_some() || formatting.layout_value.is_some() {
        let edit = super::writer_layout::parse(formatting, scratch_page)?;
        commit(&|document| document.layout_edit(&selection, &edit))?;
    }
    for (rule, enabled) in [
        (ro_writer::PageRule::KeepNext, formatting.keep_next),
        (ro_writer::PageRule::KeepLines, formatting.keep_lines),
        (
            ro_writer::PageRule::BreakBefore,
            formatting.page_break_before,
        ),
        (ro_writer::PageRule::WidowControl, formatting.widow_control),
    ] {
        if let Some(value) = enabled {
            commit(&|document| document.set_page_rule(&selection, rule, value))?;
        }
    }
    if let Some(align) = formatting.align {
        let alignment = match align {
            TextAlign::Start => Alignment::Start,
            TextAlign::Center => Alignment::Center,
            TextAlign::End => Alignment::End,
            TextAlign::Justify => Alignment::Justify,
        };
        commit(&|document| document.set_alignment(&selection, alignment))?;
    }
    if let Some(list) = formatting.list {
        commit(&|document| match list {
            ListStyle::None => document.set_list(&selection, None),
            ListStyle::Bullets => document.make_list(&selection, ListPreset::Bullets),
            ListStyle::Numbers => document.make_list(&selection, ListPreset::Numbers),
        })?;
    }
    let text = scratch.model().selected_text(&selection);
    Ok(vec![Change {
        at: at.clone(),
        before: text,
        after: formatting.summary(language),
        ..Change::default()
    }])
}
