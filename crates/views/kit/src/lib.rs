//! Общие средства пяти видов. Пакет не знает, какой документ показан.

pub mod caret;
mod chart;
pub mod code;
mod control_font;
mod figure;
mod figure_field;
mod fonts;
mod gallery;
mod gap;
mod icon;
mod illustrated;
mod local;
mod metafile;
mod outlines;
mod pattern;
mod people;
mod picture;
mod pointer;
mod proof;
mod relief;
mod svg;
mod theme;
mod typing;
mod vector;
mod warp;

use ro_i18n::Language;

pub use chart::{chart_number, paint_chart};
pub use control_font::control_font;
pub use figure::FigureBrush;
pub use figure_field::{FieldEnd, FieldPlace, FigureField};
pub use fonts::{Face, Fonts};
pub use gallery::{shape_gallery, shape_name};
pub use gap::{GAP, gap};
pub use icon::{Icon, icon_button, paint_icon, toggle_button, toggle_with_hint};
pub use illustrated::{illustrated, illustrated_check, menu_checkbox};
pub use local::{LocalPicture, LocalPictures};
pub use people::{People, Person, people_dots, person_color};
pub use picture::{Picture, Pictures};
pub use pointer::{pointer_pos, primary_edges, ruler_drag, zoom_focus, zoom_viewport};
pub use proof::Proof;
pub use ro_shapes::corner_scale;
pub use theme::{Colors, KindColor, apply, rgb};
pub use typing::{Input, Motion, anchor_ime, keep_keys, read_input, singleline};
pub use vector::{Figure, Vectors, paint_picture};
pub use warp::{Drawn, Placing};

/// То, что нужно каждому виду: язык, цвета окна и шрифты документа.
pub struct Kit {
    pub language: Language,
    pub colors: Colors,
    pub code: code::Style,
    pub fonts: Fonts,
    /// Проверка правописания.
    pub proof: Proof,
    /// Участники совместной работы над этим документом.
    pub people: People,
}

impl Kit {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            colors: Colors::light(),
            code: Default::default(),
            fonts: Fonts::load(),
            proof: Proof::default(),
            people: People::default(),
        }
    }

    /// Набор для окна, которое сейчас не рисуется: шрифты не ищутся.
    pub fn without_fonts(language: Language) -> Self {
        Self {
            language,
            colors: Colors::light(),
            code: Default::default(),
            fonts: Fonts::none(),
            proof: Proof::default(),
            people: People::default(),
        }
    }
}

/// Логических точек экрана в одном пункте документа при масштабе 100 %.
pub const SCREEN_PER_POINT: f32 = 96.0 / 72.0;
