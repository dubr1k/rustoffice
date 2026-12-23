//! Проигрывание через AVPlayer. Кадры копируются из его выхода.

use std::path::Path;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_av_foundation::{
    AVAssetReferenceRestrictions, AVPlayer, AVPlayerItem, AVPlayerItemStatus,
    AVPlayerItemVideoOutput, AVURLAsset, AVURLAssetReferenceRestrictionsKey,
};
use objc2_core_media::CMTime;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use crate::playback::frame;
use crate::{Frame, MediaError, State};

/// Долей в секунде при переходе к другому времени.
const SCALE: i32 = 600;
/// За сколько секунд до конца файл считается доигранным.
const EDGE: f64 = 0.1;

pub(crate) struct Player {
    own: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    output: Option<Retained<AVPlayerItemVideoOutput>>,
    is_running: bool,
}

impl Player {
    pub fn open(path: &Path, is_video: bool, size: Option<(u32, u32)>) -> Result<Self, MediaError> {
        let refused = || MediaError::Refused(String::new());
        let thread = MainThreadMarker::new().ok_or_else(refused)?;
        let text = path.to_str().ok_or_else(refused)?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(text));
        // Файл из чужой презентации не должен читать другие файлы и сеть.
        let limits = NSNumber::new_usize(AVAssetReferenceRestrictions::ForbidAll.0);
        // SAFETY: ключ — постоянная строка AVFoundation, его значение по
        // документации — число. Вызовы идут в главном потоке.
        let (own, item) = unsafe {
            let limits: &AnyObject = limits.as_ref();
            let options =
                NSDictionary::from_slices(&[AVURLAssetReferenceRestrictionsKey], &[limits]);
            let asset = AVURLAsset::URLAssetWithURL_options(&url, Some(&options));
            let item = AVPlayerItem::playerItemWithAsset(&asset, thread);
            (AVPlayer::playerWithPlayerItem(Some(&item), thread), item)
        };
        let output = is_video.then(|| output(size));
        if let Some(output) = &output {
            // SAFETY: выход создан выше и больше ни к чему не подключён.
            unsafe { item.addOutput(output) };
        }
        Ok(Self {
            own,
            item,
            output,
            is_running: false,
        })
    }

    pub fn play(&mut self) -> Result<(), MediaError> {
        // SAFETY: проигрыватель создан и вызывается в главном потоке.
        unsafe { self.own.play() };
        self.is_running = true;
        Ok(())
    }

    pub fn pause(&mut self) {
        // SAFETY: то же, что в `play`.
        unsafe { self.own.pause() };
        self.is_running = false;
    }

    pub fn seek(&mut self, time: f64) -> Result<(), MediaError> {
        // SAFETY: то же, что в `play`. Время конечное и не отрицательное.
        unsafe { self.own.seekToTime(CMTime::with_seconds(time, SCALE)) };
        Ok(())
    }

    pub fn set_volume(&mut self, volume: f32) {
        // SAFETY: то же, что в `play`.
        unsafe { self.own.setVolume(volume) };
    }

    pub fn state(&mut self) -> State {
        // SAFETY: то же, что в `play`.
        let (status, rate) = unsafe { (self.item.status(), self.own.rate()) };
        if status == AVPlayerItemStatus::Failed {
            return State::Failed;
        }
        if status != AVPlayerItemStatus::ReadyToPlay {
            return State::Opening;
        }
        // В конце файла система сама ставит проигрыватель на паузу.
        let end = self.duration().filter(|end| end.is_finite());
        let is_over = rate == 0.0 && end.is_some_and(|end| self.position() >= end - EDGE);
        match () {
            () if is_over => State::Over,
            () if self.is_running => State::Running,
            () => State::Paused,
        }
    }

    pub fn position(&self) -> f64 {
        // SAFETY: то же, что в `play`.
        let time = unsafe { self.own.currentTime().seconds() };
        if time.is_finite() { time } else { 0.0 }
    }

    pub fn duration(&self) -> Option<f64> {
        // SAFETY: то же, что в `play`. Пока файл не открыт, это не число.
        Some(unsafe { self.item.duration().seconds() })
    }

    pub fn frame(&mut self) -> Option<Frame> {
        let output = self.output.as_ref()?;
        // SAFETY: выход подключён к этому файлу. Второй указатель может быть
        // пустым по описанию метода.
        let buffer = unsafe {
            let time = self.item.currentTime();
            if !output.hasNewPixelBufferForItemTime(time) {
                return None;
            }
            output.copyPixelBufferForItemTime_itemTimeForDisplay(time, std::ptr::null_mut())?
        };
        pixels(&buffer)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: то же, что в `play`.
        unsafe { self.own.pause() };
    }
}

/// Выход с кадрами BGRA нужного размера.
fn output(size: Option<(u32, u32)>) -> Retained<AVPlayerItemVideoOutput> {
    // Имена постоянных kCVPixelBuffer…Key из CoreVideo.
    let mut pairs = vec![(
        NSString::from_str("PixelFormatType"),
        NSNumber::new_u32(kCVPixelFormatType_32BGRA),
    )];
    if let Some((width, height)) = size {
        pairs.push((NSString::from_str("Width"), NSNumber::new_u32(width)));
        pairs.push((NSString::from_str("Height"), NSNumber::new_u32(height)));
    }
    let keys: Vec<&NSString> = pairs.iter().map(|(key, _)| &**key).collect();
    let values: Vec<&AnyObject> = pairs.iter().map(|(_, own)| own.as_ref()).collect();
    let wanted = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &values);
    // SAFETY: все значения — числа, как требуют эти ключи.
    unsafe {
        AVPlayerItemVideoOutput::initWithPixelBufferAttributes(
            AVPlayerItemVideoOutput::alloc(),
            Some(&wanted),
        )
    }
}

fn pixels(buffer: &CVPixelBuffer) -> Option<Frame> {
    // SAFETY: буфер жив, блокировка снимается ниже.
    if unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return None;
    }
    let stride = CVPixelBufferGetBytesPerRow(buffer);
    let size = (
        CVPixelBufferGetWidth(buffer),
        CVPixelBufferGetHeight(buffer),
    );
    let start = CVPixelBufferGetBaseAddress(buffer).cast::<u8>();
    let own = (!start.is_null()).then(|| {
        // SAFETY: у заблокированного буфера BGRA по этому адресу лежит
        // `height` строк по `stride` байт, до снятия блокировки их не меняют.
        let bytes = unsafe { std::slice::from_raw_parts(start, stride * size.1) };
        frame(bytes, stride, size)
    });
    // SAFETY: снимает блокировку, поставленную выше, с тем же признаком.
    unsafe { CVPixelBufferUnlockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) };
    own
}
