//! Раздел с курсором: разрыв, бумага, поля, колонки и колонтитулы.
use super::super::grid;
use super::layout::{field, send};
use crate::request::Request;
use egui::{DragValue, Ui};
use ro_i18n::Language;
use ro_shell::Action;
use ro_view_kit::{Icon, illustrated, illustrated_check};
use ro_writer::{
    Band, BandPlace, Column, Columns, LayoutEdit as E, PageNumber, ParagraphId, Section,
    SectionStart, WriterSession,
};

pub(super) fn show(ui: &mut Ui, l: Language, session: &WriterSession, out: &mut Vec<Request>) {
    let doc = session.model();
    if let Some(place) = doc.open_band() {
        open_band(ui, l, place, out);
        return;
    }
    let section = doc.section_at(session.selection().head.paragraph);
    ui.collapsing(
        l.pick("Разметка страницы", "Page layout"),
        |ui| {
            breaks(ui, l, session, out);
            if doc.sections().nth(1).is_some() {
                ui.small(l.pick(
                    "Меняется раздел с курсором",
                    "Changes apply to the section at the cursor",
                ));
            }
            paper(ui, l, section, out);
            columns(ui, l, section, out);
        },
    );
    ui.collapsing(
        l.pick("Колонтитулы", "Headers and footers"),
        |ui| {
            numbering(ui, l, section, out);
            bands(ui, l, session, out);
        },
    );
}

pub(crate) fn breaks(ui: &mut Ui, l: Language, session: &WriterSession, out: &mut Vec<Request>) {
    let doc = session.model();
    let Ok(p) = doc.paragraph(session.selection().head.paragraph) else {
        return;
    };
    if p.place != ro_writer::Place::Body {
        return;
    }
    ui.label(l.pick(
        "Разрыв раздела после абзаца",
        "Section break after paragraph",
    ));
    let current = doc.break_after(p.id);
    ui.horizontal_wrapped(|ui| {
        let none = ui.selectable_label(current.is_none(), l.pick("Нет", "None"));
        if none.clicked() && current.is_some() {
            send(out, E::Section(None));
        }
        for start in SectionStart::CHOICES {
            let is_current = current == Some(start);
            let title = start.title();
            if ui.selectable_label(is_current, title.get(l)).clicked() && !is_current {
                send(out, E::Section(Some(start)));
            }
        }
    });
}

pub(crate) fn paper(ui: &mut Ui, l: Language, section: &Section, out: &mut Vec<Request>) {
    let p = section.page;
    ui.horizontal(|ui| {
        for (name, w, h) in [
            ("A4", 11906, 16838),
            ("A5", 8391, 11906),
            ("Letter", 12240, 15840),
        ] {
            if ui.button(name).clicked() {
                let mut page = p;
                (page.width, page.height) = if p.width > p.height { (h, w) } else { (w, h) };
                send(out, E::Paper(page));
            }
        }
    });
    let mut landscape = p.width > p.height;
    if illustrated_check(
        ui,
        &mut landscape,
        Icon::Landscape,
        l.pick("Альбомная", "Landscape"),
    )
    .changed()
    {
        let mut page = p;
        std::mem::swap(&mut page.width, &mut page.height);
        send(out, E::Paper(page));
    }
    grid(ui, "paper", |ui| {
        let mut page = p;
        for (name, v) in [
            (l.pick("Ширина", "Width"), &mut page.width),
            (l.pick("Высота", "Height"), &mut page.height),
            (l.pick("Слева", "Left"), &mut page.margin_left),
            (l.pick("Справа", "Right"), &mut page.margin_right),
            (l.pick("Сверху", "Top"), &mut page.margin_top),
            (l.pick("Снизу", "Bottom"), &mut page.margin_bottom),
            (
                l.pick("До верхнего колонтитула", "Header from edge"),
                &mut page.header,
            ),
            (
                l.pick("До нижнего колонтитула", "Footer from edge"),
                &mut page.footer,
            ),
        ] {
            if let Some(n) = field(ui, l, name, *v as i32, 0, 20) {
                *v = n as u32;
            }
        }
        if p != page {
            send(out, E::Paper(page));
        }
    });
}

pub(crate) fn columns(ui: &mut Ui, l: Language, section: &Section, out: &mut Vec<Request>) {
    let known = &section.columns;
    grid(ui, "columns", |ui| {
        ui.label(l.pick("Колонки", "Columns"));
        let mut count = known.count;
        let drag = DragValue::new(&mut count)
            .range(1..=Columns::MAX)
            .update_while_editing(false);
        if ui.add(drag).changed() {
            send(out, resized(section, count));
        }
        ui.end_row();
        if known.count > 1 && known.own.is_empty() {
            let label = l.pick("Промежуток", "Spacing");
            if let Some(gap) = field(ui, l, label, known.gap as i32, 0, 20) {
                send(out, E::ColumnGap(gap as u32));
            }
        }
    });
    if known.count < 2 {
        return;
    }
    let mut is_equal = known.own.is_empty();
    let label = l.pick("Равной ширины", "Equal width");
    if ui.checkbox(&mut is_equal, label).changed() {
        send(
            out,
            match is_equal {
                true => E::Columns(known.count),
                false => E::OwnColumns(known.places(section.room())),
            },
        );
        return;
    }
    let mut own = known.own.clone();
    let count = own.len();
    grid(ui, "own-columns", |ui| {
        for (index, column) in own.iter_mut().enumerate() {
            let number = index + 1;
            let label = match l {
                Language::Russian => format!("Колонка {number}"),
                Language::English => format!("Column {number}"),
            };
            if let Some(width) = field(ui, l, &label, column.width as i32, 200, 20) {
                column.width = width as u32;
            }
            if number < count {
                let label = l.pick("Промежуток", "Spacing");
                if let Some(gap) = field(ui, l, label, column.gap as i32, 0, 20) {
                    column.gap = gap as u32;
                }
            }
        }
    });
    if own != known.own {
        send(out, E::OwnColumns(own));
    }
}

/// Другое число колонок. У колонок разной ширины оно сохраняет прежние,
/// пока новым хватает места.
fn resized(section: &Section, count: u8) -> E {
    let known = &section.columns;
    if known.own.is_empty() || count < 2 {
        return E::Columns(count);
    }
    let mut own = known.own.clone();
    let count = usize::from(count);
    if count < own.len() {
        own.truncate(count);
        return E::OwnColumns(own);
    }
    // Новые колонки делят место последней.
    let Some(last) = own.pop() else {
        return E::Columns(count as u8);
    };
    let parts = (count - own.len()) as u32;
    let free = last.width.saturating_sub(known.gap * (parts - 1));
    let column = Column {
        width: free / parts,
        gap: known.gap,
    };
    own.resize(count, column);
    E::OwnColumns(own)
}

fn numbering(ui: &mut Ui, l: Language, section: &Section, out: &mut Vec<Request>) {
    let mut first = section.has_first;
    let label = l.pick("Особая первая страница", "Different first page");
    if ui.checkbox(&mut first, label).changed() {
        send(out, E::FirstPage(first));
    }
    let mut is_own = section.number.is_some();
    let label = l.pick("Начать нумерацию заново", "Restart page numbering");
    if ui.checkbox(&mut is_own, label).changed() {
        send(out, E::Start(is_own.then_some(1)));
    }
    if let Some(mut number) = section.number {
        ui.horizontal(|ui| {
            ui.label(l.pick("Начать с", "Start at"));
            let drag = DragValue::new(&mut number)
                .range(1..=32767)
                .update_while_editing(false);
            if ui.add(drag).changed() {
                send(out, E::Start(Some(number)));
            }
        });
    }
}

/// Панель, пока открыт колонтитул.
fn open_band(ui: &mut Ui, l: Language, place: BandPlace, out: &mut Vec<Request>) {
    ui.strong(Band::title(place.index).get(l));
    for (number, label) in [
        (PageNumber::Page, l.pick("Номер страницы", "Page number")),
        (PageNumber::Pages, l.pick("Число страниц", "Page count")),
    ] {
        if ui.button(label).clicked() {
            out.push(Request::Commit(Action::InsertNumber(number)));
        }
    }
    let close = l.pick("Закрыть колонтитул", "Close header or footer");
    if ui.button(close).clicked() {
        out.push(Request::Commit(Action::OpenBand(None)));
    }
}

pub(crate) fn bands(ui: &mut Ui, l: Language, session: &WriterSession, out: &mut Vec<Request>) {
    let doc = session.model();
    let end = doc.section_end(session.selection().head.paragraph);
    let mut has_even = doc.has_even;
    let label = l.pick("Свои для чётных страниц", "Different even pages");
    if ui.checkbox(&mut has_even, label).changed() {
        send(out, E::EvenPages(has_even));
    }
    ui.small(l.pick(
        "Номер страницы — {PAGE}, число страниц — {PAGES}. Рисунки, таблицы и оформление добавляются в открытом колонтитуле: дважды щёлкните по полю листа",
        "Page number is {PAGE}, page count is {PAGES}. Open a header or footer to add pictures, tables and formatting: double-click the page margin",
    ));
    let has_first = doc.section(end).has_first;
    let is_first = doc.sections().next().is_some_and(|(first, _)| first == end);
    for index in 0..Band::COUNT {
        if (index / 2 == 1 && !has_first) || (index / 2 == 2 && !doc.has_even) {
            continue;
        }
        ui.push_id((session.id(), index), |ui| {
            band(ui, l, session, (end, index), is_first, out);
        });
    }
}

fn band(
    ui: &mut Ui,
    l: Language,
    session: &WriterSession,
    (end, index): (Option<ParagraphId>, usize),
    is_first: bool,
    out: &mut Vec<Request>,
) {
    let known = session.model().band(end, index);
    ui.label(Band::title(index).get(l));
    if !is_first {
        let is_own = known.is_some_and(|(owner, _)| owner == end);
        let mut is_same = !is_own;
        let label = l.pick("Как в предыдущем разделе", "Same as the previous section");
        if ui.checkbox(&mut is_same, label).changed() {
            send(out, E::OwnBand(index, !is_same));
        }
    }
    let band = known.map(|(_, band)| band);
    let is_plain = band.is_none_or(Band::is_plain);
    let mut text = band.map_or_else(String::new, Band::text);
    if is_plain {
        let line = egui::TextEdit::multiline(&mut text)
            .id_salt("text")
            .desired_rows(1)
            .desired_width(ui.available_width());
        if ui.add(line).changed() {
            send(out, E::Band(index, text));
        }
    } else if !text.trim().is_empty() {
        ui.add(egui::Label::new(text).truncate());
    }
    let is_locked = band.is_some_and(|band| band.is_protected);
    let icon = if index.is_multiple_of(2) {
        Icon::Header
    } else {
        Icon::Footer
    };
    let open = illustrated(icon, l.pick("Открыть для правки", "Open for editing"));
    if ui.add_enabled(!is_locked, open).clicked() {
        out.push(Request::Commit(Action::OpenBand(Some(index))));
    }
}
