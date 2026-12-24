//! Вид Slides: слайд с правкой на месте, миниатюры, сортировщик и показ. Один и
//! тот же код рисует слайд во всех этих местах.

mod body;
mod edge;
mod film;
mod fit;
mod grid;
mod guides;
mod keys;
mod letters;
mod morph;
mod pages;
mod paint;
mod people;
mod picks;
mod pointer;
mod pose;
mod presenter;
mod rehearsal;
mod route;
mod show;
mod solid;
mod sorter;
mod strip;
mod symbols;
mod tabs;
mod turn;
mod view;

pub use film::{Film, Films, Still};
pub use guides::CustomGuides;
pub use pages::SlidePages;
pub use presenter::spoken;
pub use rehearsal::Take;
pub use ro_motion::Act;
pub use show::{Begin, ShowEvent, SlideShow};
pub use strip::{StripShown, Transfer};
pub use view::{SlidesShown, SlidesView};
