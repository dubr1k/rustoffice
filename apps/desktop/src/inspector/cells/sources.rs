//! Данные из других книг, подключения, запросы и модель данных.

mod preview;

use crate::buttons::pill;
use egui::{RichText, TextEdit, Ui};
use ro_calc::{BookLink, LinkKind};
use ro_i18n::{Language, Phrase};
use ro_session::DocumentId;
use ro_sheets::{Connection, DataModel, Query, SheetsSession};
use ro_view_kit::Kit;

use crate::linked_books::BookRequest;
use crate::request::Request;

const TITLE: Phrase = Phrase::new("Внешние данные", "External data");

#[derive(Default)]
pub(super) struct Panel {
    document: Option<DocumentId>,
    preview: preview::Panel,
    from: String,
    is_linked: bool,
    /// Раздел открыла команда.
    is_open: bool,
    wants_focus: bool,
}

impl Panel {
    pub fn open(&mut self) {
        self.is_open = true;
        self.wants_focus = true;
    }
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    panel: &mut Panel,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    if panel.document != Some(session.id()) {
        *panel = Panel {
            document: Some(session.id()),
            is_open: panel.is_open,
            wants_focus: panel.wants_focus,
            ..Panel::default()
        };
    }
    let is_asked = std::mem::take(&mut panel.is_open);
    let header = egui::CollapsingHeader::new(TITLE.get(language))
        .id_salt("external data")
        .open(is_asked.then_some(true));
    header.show(ui, |ui| {
        import(ui, language, panel, output);
        panel.preview.show(ui, language, session);
        let model = session.model();
        for (at, link) in model.book.links().iter().enumerate() {
            ui.push_id(("book", at), |ui| book(ui, language, at, link, output));
        }
        let sources = &model.sources;
        for (at, own) in sources.connections.iter().enumerate() {
            ui.push_id(("connection", at), |ui| connection(ui, language, own));
        }
        for (at, own) in sources.queries.iter().enumerate() {
            ui.push_id(("query", at), |ui| query(ui, language, own));
        }
        if let Some(own) = &sources.model {
            data_model(ui, language, own);
        }
    });
}

fn import(ui: &mut Ui, language: Language, panel: &mut Panel, output: &mut Vec<Request>) {
    let title = language.pick("Диапазон другой книги", "Range of another workbook");
    let label = ui.label(title);
    let field = ro_view_kit::singleline(&mut panel.from)
        .hint_text(language.pick("Лист1!A1:C10", "Sheet1!A1:C10"))
        .desired_width(f32::INFINITY);
    let field = ui.add(field).labelled_by(label.id);
    let field = field.on_hover_text(language.pick(
        "Без адреса вставляется всё заполненное на первом листе",
        "Without an address everything filled on the first sheet is inserted",
    ));
    if std::mem::take(&mut panel.wants_focus) {
        field.request_focus();
        field.scroll_to_me(None);
    }
    let title = language.pick("Оставить связь с книгой", "Keep a link to the workbook");
    ui.checkbox(&mut panel.is_linked, title);
    let title = language.pick("Вставить из книги…", "Insert from a workbook…");
    if ui.button(title).clicked() {
        output.push(Request::UseBook(BookRequest::Import {
            from: panel.from.clone(),
            is_linked: panel.is_linked,
        }));
    }
}

fn book(ui: &mut Ui, language: Language, at: usize, link: &BookLink, output: &mut Vec<Request>) {
    ui.add_space(6.0);
    let name = match link.name() {
        name if name.is_empty() => language.pick("Без имени", "Unnamed").to_owned(),
        name => name,
    };
    ui.label(RichText::new(name).strong())
        .on_hover_text(link.location());
    let is_program = link.kind == LinkKind::Program;
    if is_program {
        ui.label(language.pick(
            "Данные другой программы. Не обновляются.",
            "Data of another program. It is not updated.",
        ));
    }
    let mut run = |request| output.push(Request::UseBook(request));
    ui.horizontal_wrapped(|ui| {
        if !is_program {
            let title = language.pick("Обновить…", "Update…");
            if ui.add(pill(title)).clicked() {
                run(BookRequest::Update {
                    link: at,
                    relink: false,
                });
            }
            let title = language.pick("Сменить источник…", "Change source…");
            if ui.add(pill(title)).clicked() {
                run(BookRequest::Update {
                    link: at,
                    relink: true,
                });
            }
        }
        let button = ui.add(pill(language.pick("Разорвать", "Break")));
        let button = button.on_hover_text(language.pick(
            "Формулы со связью станут значениями",
            "Linked formulas become values",
        ));
        if button.clicked() {
            run(BookRequest::Break(at));
        }
    });
}

fn note(ui: &mut Ui, text: &str) {
    if !text.is_empty() {
        ui.add(egui::Label::new(text).wrap().selectable(true));
    }
}

fn connection(ui: &mut Ui, language: Language, own: &Connection) {
    let title = language.pick("Подключение", "Connection");
    egui::CollapsingHeader::new(format!("{title}: {}", own.name))
        .id_salt("connection")
        .show(ui, |ui| {
            note(ui, &own.description);
            note(ui, &own.source);
            note(ui, &own.command);
            let text = language.pick(
                "Программа к этому источнику не обращается.",
                "The application does not contact this source.",
            );
            note(ui, text);
        });
}

fn query(ui: &mut Ui, language: Language, own: &Query) {
    let title = language.pick("Запрос", "Query");
    egui::CollapsingHeader::new(format!("{title}: {}", own.name))
        .id_salt("query")
        .show(ui, |ui| {
            ui.weak(language.pick(
                "Только просмотр. Запрос не выполняется.",
                "Read only. The query is not run.",
            ));
            if !own.steps.is_empty() {
                ui.strong(language.pick("Шаги Power Query", "Power Query steps"));
                for (i, step) in own.steps.iter().enumerate() {
                    note(ui, &format!("{}. {step}", i + 1));
                }
            }
            let mut text = own.text.as_str();
            let field = TextEdit::multiline(&mut text).code_editor();
            ui.add(field.desired_rows(4).desired_width(f32::INFINITY));
        });
}

fn data_model(ui: &mut Ui, language: Language, own: &DataModel) {
    egui::CollapsingHeader::new(language.pick("Модель данных", "Data model"))
        .id_salt("data model")
        .show(ui, |ui| {
            for table in &own.tables {
                note(ui, table);
            }
            for relation in &own.relations {
                let ((from, column), (to, key)) = (&relation.from, &relation.to);
                note(ui, &format!("{from}[{column}] → {to}[{key}]"));
            }
        });
}
