//! Номера записей.

pub const DOCUMENT: u16 = 0x03E8;
pub const DOCUMENT_ATOM: u16 = 0x03E9;
pub const END: u16 = 0x03EA;
pub const SLIDE: u16 = 0x03EE;
pub const SLIDE_ATOM: u16 = 0x03EF;
pub const NOTES: u16 = 0x03F0;
pub const NOTES_ATOM: u16 = 0x03F1;
pub const ENVIRONMENT: u16 = 0x03F2;
pub const PERSIST: u16 = 0x03F3;
pub const MASTER: u16 = 0x03F8;
pub const TRANSITION: u16 = 0x03F9;
pub const VBA: u16 = 0x03FF;
pub const VBA_ATOM: u16 = 0x0400;
pub const SHOW_OPTIONS: u16 = 0x0401;
pub const OBJECTS: u16 = 0x0409;
pub const OBJECTS_ATOM: u16 = 0x040A;
pub const DRAWING_GROUP: u16 = 0x040B;
pub const DRAWING: u16 = 0x040C;
pub const SHOWS: u16 = 0x0410;
pub const SHOW: u16 = 0x0411;
pub const SHOW_SLIDES: u16 = 0x0412;
/// Какой колонтитул представляет фигура: так пишет PowerPoint 2007.
pub const NEW_HOLDER: u16 = 0x0420;
pub const LIST: u16 = 0x07D0;
pub const FONTS: u16 = 0x07D5;
pub const SCHEME: u16 = 0x07F0;
pub const OBJECT_REF: u16 = 0x0BC1;
pub const HOLDER: u16 = 0x0BC3;
/// Составной файл проекта VBA.
pub const STORAGE: u16 = 0x1011;
pub const OUTLINE_REF: u16 = 0x0F9E;
pub const TEXT_HEADER: u16 = 0x0F9F;
pub const TEXT_WIDE: u16 = 0x0FA0;
pub const TEXT_STYLE: u16 = 0x0FA1;
pub const MASTER_STYLE: u16 = 0x0FA3;
pub const RULER: u16 = 0x0FA6;
pub const TEXT_NARROW: u16 = 0x0FA8;
pub const TEXT_LANGUAGE: u16 = 0x0FA9;
pub const NUMBERING: u16 = 0x0FAC;
/// Нумерация текстов, которые лежат в списке слайдов.
pub const OUTLINE_NUMBERING: u16 = 0x0FAE;
pub const OUTLINE_NUMBERING_HEAD: u16 = 0x0FAF;
pub const FONT: u16 = 0x0FB7;
pub const STRING: u16 = 0x0FBA;
pub const LINK_ID: u16 = 0x0FD3;
pub const LINK: u16 = 0x0FD7;
pub const NUMBER_FIELD: u16 = 0x0FD8;
pub const FOOTERS: u16 = 0x0FD9;
pub const FOOTERS_ATOM: u16 = 0x0FDA;
pub const LINK_RANGE: u16 = 0x0FDF;
pub const SLIDES: u16 = 0x0FF0;
pub const ACTION: u16 = 0x0FF2;
pub const ACTION_ATOM: u16 = 0x0FF3;
pub const EDIT: u16 = 0x0FF5;
pub const USER: u16 = 0x0FF6;
pub const DATE_FIELD: u16 = 0x0FF7;
pub const ANY_DATE_FIELD: u16 = 0x0FF8;
pub const HEADER_FIELD: u16 = 0x0FF9;
pub const FOOTER_FIELD: u16 = 0x0FFA;
pub const ANIMATION: u16 = 0x1014;
pub const RTF_DATE_FIELD: u16 = 0x1015;
pub const TAGS: u16 = 0x1388;
pub const TAG: u16 = 0x138A;
pub const TAG_DATA: u16 = 0x138B;
pub const DIRECTORY: u16 = 0x1772;
pub const COMMENT: u16 = 0x2EE0;
pub const COMMENT_ATOM: u16 = 0x2EE1;
pub const CIPHER: u16 = 0x2F14;
/// Шкала времени PowerPoint 2002.
pub const TIMELINE: u16 = 0xF144;

/// Свойства группы OfficeArt, представляющей таблицу.
pub const TABLE: u16 = 0x039F;
pub const ROW_HEIGHTS: u16 = 0x03A0;
