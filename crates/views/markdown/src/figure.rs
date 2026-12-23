//! Рисунки предпросмотра. Показываются только файлы рядом с документом, по
//! сетевым адресам программа ничего не запрашивает.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::accesskit::Role;
use egui::{
    Color32, Context, CursorIcon, Label, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, pos2, text::LayoutJob, vec2,
};
use ro_diagrams_view::Diagrams;
use ro_i18n::{Phrase, tr};
use ro_markdown::{Inline, local_picture};
use ro_view_kit::{LocalPicture, LocalPictures};

use crate::tree::Tree;

/// Чтение файла по пути документа и адресу рисунка в нём.
pub type ReadPicture = Arc<dyn Fn(&Path, &str) -> Option<Vec<u8>> + Send + Sync>;

/// Где лежат рисунки документа.
#[derive(Clone, Copy)]
pub struct PictureFolder<'a> {
    /// Файл самого документа.
    pub document: &'a Path,
    pub read: &'a ReadPicture,
}

/// Рисунки и диаграммы открытого документа.
#[derive(Default)]
pub(crate) struct Figures {
    pub diagrams: Diagrams,
    pictures: LocalPictures,
    document: Option<PathBuf>,
    read: Option<ReadPicture>,
}

impl Figures {
    pub fn begin(&mut self, ctx: &Context, folder: Option<PictureFolder<'_>>) {
        let document = folder.map(|folder| folder.document);
        // После сохранения в другую папку те же адреса ведут к другим файлам.
        if self.document.as_deref() != document {
            self.document = document.map(Path::to_owned);
            self.pictures.clear();
        }
        self.read = folder.map(|folder| Arc::clone(folder.read));
        self.pictures.begin(ctx);
    }

    fn find(&mut self, ctx: &Context, target: &str) -> Found {
        let Some(address) = local_picture(target) else {
            return Found::Not(Phrase::new(
                "Рисунки из сети не загружаются.",
                "Pictures from the network are not downloaded.",
            ));
        };
        let (Some(document), Some(read)) = (&self.document, &self.read) else {
            return Found::Not(Phrase::new(
                "Сохраните документ, чтобы увидеть рисунок рядом с ним.",
                "Save the document to see a picture stored next to it.",
            ));
        };
        let (document, read) = (document.clone(), Arc::clone(read));
        let name = address.clone();
        let load = move || read(&document, &address);
        match self.pictures.get(ctx, &name, load) {
            LocalPicture::Ready(texture, size) => Found::Ready(texture, size),
            LocalPicture::Loading(size) => Found::Loading(size),
            LocalPicture::Missing => Found::Not(Phrase::new(
                "Нет такого файла PNG или JPEG в папке документа.",
                "There is no such PNG or JPEG file in the document folder.",
            )),
        }
    }
}

enum Found {
    Ready(egui::TextureHandle, Vec2),
    Loading(Option<Vec2>),
    Not(Phrase),
}

/// Размер на экране: рисунок не шире строки.
fn fit(size: Vec2, zoom: f32, width: f32) -> Vec2 {
    let size = size * zoom;
    let ratio = (width / size.x.max(1.0)).min(1.0);
    (size * ratio).max(vec2(1.0, 1.0))
}

impl Tree<'_> {
    /// Ширина рисунка в ячейке таблицы, пока ширина столбца не выбрана.
    pub(crate) fn figure_width(&mut self, ui: &Ui, inline: &Inline, size: f32) -> f32 {
        let target = inline.target.as_deref().unwrap_or_default();
        match self.figures.find(ui.ctx(), target) {
            Found::Ready(_, own) | Found::Loading(Some(own)) => own.x * self.zoom,
            // Место для надписи вместо рисунка.
            _ => (inline.text.chars().count() + 12) as f32 * size * 0.55,
        }
    }

    pub(crate) fn figure(&mut self, ui: &mut Ui, inline: &Inline, size: f32, bold: bool) {
        let target = inline.target.as_deref().unwrap_or_default();
        let sense = match inline.link {
            Some(_) => Sense::click(),
            None => Sense::hover(),
        };
        let width = ui.max_rect().width();
        let (response, note) = match self.figures.find(ui.ctx(), target) {
            Found::Ready(texture, own) => {
                let place = fit(own, self.zoom, width);
                let (rect, response) = ui.allocate_exact_size(place, sense);
                if ui.is_rect_visible(rect) {
                    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    let painter = ui.painter();
                    painter.image(texture.id(), rect, whole, Color32::WHITE);
                }
                (response, None)
            }
            Found::Loading(Some(own)) => {
                let place = fit(own, self.zoom, width);
                (ui.allocate_exact_size(place, sense).1, None)
            }
            Found::Loading(None) => (self.stand_in(ui, inline, size, bold), None),
            Found::Not(reason) => (self.stand_in(ui, inline, size, bold), Some(reason)),
        };
        self.describe(ui, inline, response, note);
    }

    /// Надпись на месте рисунка, которого нет.
    fn stand_in(&mut self, ui: &mut Ui, inline: &Inline, size: f32, bold: bool) -> Response {
        let language = self.kit.language;
        let text = match inline.text.trim() {
            "" => language.pick("[рисунок]", "[picture]").to_owned(),
            name => tr!(language, "[рисунок: {name}]", "[picture: {name}]"),
        };
        let mut format = self.format(ui, inline.style, size, bold);
        format.color = self.kit.colors.weak;
        let label = Label::new(LayoutJob::single_section(text, format));
        ui.add(match inline.link {
            Some(_) => label.selectable(false).sense(Sense::click()),
            None => label.selectable(true),
        })
    }

    /// Подсказка, имя для чтения с экрана и ссылка, в которую вложен рисунок.
    fn describe(&mut self, ui: &Ui, inline: &Inline, response: Response, reason: Option<Phrase>) {
        let (colors, language) = (self.kit.colors, self.kit.language);
        let target = inline.target.as_deref().unwrap_or_default();
        let name = match inline.text.trim() {
            "" => target,
            name => name,
        };
        let role = match inline.link {
            Some(_) => Role::Link,
            None => Role::Image,
        };
        response.widget_info(|| WidgetInfo::labeled(role, true, name));
        let mut note = inline.link.as_deref().unwrap_or(target).to_owned();
        if let Some(reason) = reason {
            note = format!("{note}\n{}", reason.get(language));
        }
        let response = response.on_hover_text(note);
        let Some(link) = &inline.link else {
            return;
        };
        self.links.push((response.rect, link.clone()));
        if response.has_focus() {
            let ring = Stroke::new(2.0, colors.focus);
            let area = response.rect.expand(2.0);
            let painter = ui.painter();
            painter.rect_stroke(area, 2.0, ring, StrokeKind::Outside);
        }
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.pressed.link = Some(link.clone());
        }
    }
}
