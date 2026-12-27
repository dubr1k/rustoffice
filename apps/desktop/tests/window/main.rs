//! Окно целиком: клавиши и щелчки проходят тот же путь, что у пользователя.

mod accessibility;
mod assistant;
mod code;
mod desk;
mod editing;
mod entry;
mod fields;
mod outline;
mod pdf_images;
mod pdf_navigation;
mod pdf_thumbnails;
mod recognition;
mod slides;
mod sorting;
mod spacing;
#[cfg(target_os = "macos")]
mod trackpad;
mod versions;
mod word_count;
