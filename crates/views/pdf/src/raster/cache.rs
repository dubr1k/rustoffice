//! Общий бюджет текстур страницы, навигации и увеличенного фрагмента.

use super::{ImageKey, Job, Picture, Raster};

/// Дополнительные масштабы двух страниц разворота. Удаляем их раньше
/// основных изображений, чтобы они не мешали прокрутке длинных документов.
const RECENT_SCALES: usize = 4;

impl Raster {
    /// При отдалении подходит уже готовый растр большей плотности.
    /// При приближении учитываем и запас в ещё не завершённой отрисовке.
    pub(crate) fn pinch_scale(&self, page: ImageKey, scale: f32, reserve: f32) -> f32 {
        let fits = |job: &Job| job.page == page && job.region.is_none() && job.scale >= scale;
        if let Some(picture) = self
            .pages
            .get(&page)
            .into_iter()
            .chain(&self.recent)
            .find(|p| p.epoch == self.epoch && fits(&p.job))
        {
            return picture.job.scale;
        }
        let state = self.shared.lock();
        state
            .pending
            .iter()
            .chain(&state.jobs)
            .find(|j| fits(j))
            .map_or(reserve, |j| j.scale)
    }

    /// Пока шла отрисовка, повторный запрос мог уже получить текстуру.
    pub(super) fn loaded(&self, job: Job) -> bool {
        let matches = |picture: &Picture| picture.epoch == self.epoch && picture.job == job;
        if job.region.is_some() {
            self.detail.as_ref().is_some_and(matches)
        } else {
            self.pages.get(&job.page).is_some_and(matches) || self.recent.iter().any(matches)
        }
    }

    pub(super) fn remember(&mut self, picture: Picture) {
        let job = picture.job;
        if let Some(old) = self.pages.insert(job.page, picture)
            && !job.page.thumbnail
            && old.epoch == self.epoch
            && old.job != job
        {
            if self.recent.len() == RECENT_SCALES {
                self.recent.pop_front();
            }
            self.recent.push_back(old);
        }
    }

    /// Применяем только точное совпадение, включая поворот, ночной режим
    /// и источник. Крупный фрагмент хранится отдельно от целых страниц.
    pub(super) fn restore(&mut self, job: Job) {
        if job.region.is_some() {
            return;
        }
        let Some(current) = self.pages.get_mut(&job.page) else {
            return;
        };
        // Окно запрашивает страницы до рисования. Даже если бюджет исчерпан,
        // нельзя выбросить возвращённую страницу между этими двумя шагами.
        current.used = self.frame;
        if current.job != job
            && let Some(index) = self.recent.iter().position(|p| p.job == job)
            && let Some(mut found) = self.recent.remove(index)
        {
            found.used = self.frame;
            self.remember(found);
        }
    }

    pub(super) fn forget(&mut self, limit: usize) {
        let mut total: usize = self
            .pages
            .values()
            .chain(&self.recent)
            .chain(&self.detail)
            .map(|p| p.pixels)
            .sum();
        while total > limit {
            if let Some(old) = self.recent.pop_front() {
                total -= old.pixels;
                continue;
            }
            let oldest = self.pages.iter().min_by_key(|(_, picture)| picture.used);
            let Some((page, size)) = oldest
                .filter(|(_, picture)| picture.used != self.frame)
                .map(|(page, picture)| (*page, picture.pixels))
            else {
                // На экране остались только текстуры текущего кадра.
                return;
            };
            self.pages.remove(&page);
            total -= size;
        }
    }
}
