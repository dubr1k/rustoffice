//! Сборка пакета OOXML из явно записанных частей.

use ro_codecs::Limits;
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_opc::Package;

pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub const OFFICE: &str = "application/vnd.openxmlformats-officedocument";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Ошибка генератора — ошибка в этом же пакете, а не во входных данных.
pub struct Archive(Package);

impl Archive {
    /// Стили, тема и служебные части нового документа. Содержимое заменяется.
    pub fn new(kind: DocumentKind, language: Language) -> Self {
        let mut options = OpenOptions::default();
        options.environment.language = language;
        let document = OpenDocument::blank(kind, &options).expect("новый документ");
        let bytes = document.write().expect("запись нового документа");
        Self(Package::open(bytes, Limits::default()).expect("пакет"))
    }

    pub fn replace(&mut self, name: &str, body: &str) {
        let bytes = format!("{HEAD}{body}").into_bytes();
        self.0.replace(name, bytes).expect("замена части");
    }

    /// Правит часть нового документа. Искомый текст обязан найтись.
    pub fn change(&mut self, name: &str, from: &str, to: &str) {
        let bytes = self.0.part(name).expect("часть").to_vec();
        let text = String::from_utf8(bytes).expect("текст части");
        assert!(text.contains(from), "{name}: {from}");
        let text = text.replacen(from, to, 1);
        self.0.replace(name, text.into_bytes()).expect("замена");
    }

    pub fn add(&mut self, name: &str, content_type: &str, body: &str) {
        self.add_bytes(name, content_type, format!("{HEAD}{body}").into_bytes());
    }

    pub fn add_bytes(&mut self, name: &str, content_type: &str, bytes: Vec<u8>) {
        let result = self.0.add_part(name, content_type, bytes);
        result.expect("новая часть");
    }

    /// Повторяет часть под другим именем.
    pub fn copy(&mut self, from: &str, to: &str, content_type: &str) {
        let bytes = self.0.part(from).expect("часть").to_vec();
        self.add_bytes(to, content_type, bytes);
    }

    /// Связывает части и возвращает идентификатор связи.
    pub fn link(&mut self, source: &str, kind: &str, target: &str) -> String {
        let kind = format!("{REL}/{kind}");
        let result = self.0.add_relationship(source, &kind, target);
        result.expect("связь")
    }

    /// Связь с макропроектом: её вид задаёт Microsoft.
    pub fn link_project(&mut self, source: &str, target: &str) {
        let kind = "http://schemas.microsoft.com/office/2006/relationships/vbaProject";
        let result = self.0.add_relationship(source, kind, target);
        result.expect("связь");
    }

    /// Связь с адресом за пределами файла.
    pub fn link_outside(&mut self, source: &str, kind: &str, target: &str) -> String {
        let id = self.link(source, kind, "outside");
        let (folder, file) = source.rsplit_once('/').unwrap_or(("", source));
        let part = format!("{folder}/_rels/{file}.rels");
        let bytes = self.0.part(&part).expect("связи").to_vec();
        let text = String::from_utf8(bytes).expect("текст связей");
        let start = text.find(&format!("\"{id}\"")).expect("новая связь");
        let from = text[start..].find("Target=\"").expect("адрес") + start;
        let to = text[from + 8..].find('"').expect("конец адреса") + from + 9;
        let outside = format!("Target=\"{target}\" TargetMode=\"External\"");
        let text = format!("{}{outside}{}", &text[..from], &text[to..]);
        self.0.replace(&part, text.into_bytes()).expect("замена");
        id
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0.to_bytes().expect("архив")
    }
}
