//! Номера видов объектов. Номера до ста у каждой программы свои.

/// Корень Numbers и Keynote.
pub const DOCUMENT: u32 = 1;

// Numbers.
pub const SHEET: u32 = 2;
pub const FORM_SHEET: u32 = 3;

// Keynote.
pub const SHOW: u32 = 2;
pub const SLIDE_NODE: u32 = 4;
pub const SLIDES: [u32; 2] = [5, 6];
pub const PLACEHOLDER: u32 = 7;
pub const SLIDE_STYLE: u32 = 9;
pub const NOTE: u32 = 15;

// Pages.
pub const PAGES_DOCUMENT: u32 = 10_000;
pub const FLOATING: u32 = 10_010;
pub const SECTION: u32 = 10_011;
pub const SETTINGS: u32 = 10_012;
pub const PAGE_MASTER: u32 = 10_143;

// Текст.
pub const STORAGES: [u32; 2] = [2001, 2005];
pub const DRAWABLE_ATTACHMENT: u32 = 2003;
pub const FOOTNOTE: u32 = 2008;
pub const TEXT_SHAPE: u32 = 2011;
pub const HIGHLIGHT: u32 = 2013;
/// Отметка с примечанием поверх страницы.
pub const REMARK: u32 = 2014;
pub const CHARACTER_STYLE: u32 = 2021;
pub const PARAGRAPH_STYLE: u32 = 2022;
pub const LIST_STYLE: u32 = 2023;
pub const COLUMN_STYLE: u32 = 2024;
pub const HYPERLINK: u32 = 2032;
pub const NUMBER_ATTACHMENT: u32 = 2043;
pub const CHANGE: u32 = 2060;
pub const CHANGE_SESSION: u32 = 2062;

// Рисование.
pub const AUTHOR: u32 = 212;
pub const SHAPE: u32 = 3004;
pub const IMAGE: u32 = 3005;
pub const MASK: u32 = 3006;
pub const MOVIE: u32 = 3007;
pub const GROUP: u32 = 3008;
pub const CONNECTION: u32 = 3009;
pub const COMMENT: u32 = 3056;

// Таблицы и диаграммы.
pub const CALC_ENGINE: u32 = 4000;
pub const OWNER_DEPENDENCIES: u32 = 4008;
pub const CHART: u32 = 5021;
pub const CHART_NON_STYLE: u32 = 5023;
pub const AXIS_NON_STYLE: u32 = 5027;
pub const SERIES_STYLE: u32 = 5028;
pub const SERIES_NON_STYLE: u32 = 5029;
pub const TABLE_INFO: u32 = 6000;
pub const TABLE_MODEL: u32 = 6001;
pub const TILE: u32 = 6002;
pub const TABLE_STYLE: u32 = 6003;
pub const CELL_STYLE: u32 = 6004;
pub const DATA_LIST: u32 = 6005;
pub const HEADERS: u32 = 6006;
pub const PAGES_TABLE: u32 = 6007;
pub const DATA_SEGMENT: u32 = 6011;
pub const MERGE_MAP: u32 = 6144;
pub const RICH_TEXT: u32 = 6218;
pub const STROKES: u32 = 6305;
pub const STROKE_LAYER: u32 = 6306;

/// Описание приложенных файлов.
pub const PACKAGE: u32 = 11_006;
