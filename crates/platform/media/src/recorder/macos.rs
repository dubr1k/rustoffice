//! Запись через AVAudioRecorder. Система пишет в файл, после записи он
//! стирается.

use std::path::{Path, PathBuf};

use block2::RcBlock;
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_avf_audio::{
    AVAudioRecorder, AVFormatIDKey, AVLinearPCMBitDepthKey, AVLinearPCMIsBigEndianKey,
    AVLinearPCMIsFloatKey, AVNumberOfChannelsKey, AVSampleRateKey,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use crate::sound::RATE;
use crate::{LONGEST_MINUTES, MediaError, Sound};

/// `kAudioFormatLinearPCM`.
const PCM: u32 = u32::from_be_bytes(*b"lpcm");

pub(crate) struct Recorder {
    own: Retained<AVAudioRecorder>,
    path: PathBuf,
}

impl Recorder {
    pub fn start(folder: &Path) -> Result<Self, MediaError> {
        allowed()?;
        let path = folder.join("voice.wav");
        let refused = || MediaError::Refused(String::new());
        let text = path.to_str().ok_or_else(refused)?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(text));
        // SAFETY: ключи — постоянные строки AVFAudio. Типы значений отвечают
        // документации каждого ключа.
        let settings = unsafe {
            let pairs = [
                (AVFormatIDKey, NSNumber::new_u32(PCM)),
                (AVSampleRateKey, NSNumber::new_f64(f64::from(RATE))),
                (AVNumberOfChannelsKey, NSNumber::new_u32(1)),
                (AVLinearPCMBitDepthKey, NSNumber::new_u32(16)),
                (AVLinearPCMIsFloatKey, NSNumber::new_bool(false)),
                (AVLinearPCMIsBigEndianKey, NSNumber::new_bool(false)),
            ];
            let keys: Option<Vec<&NSString>> = pairs.iter().map(|(key, _)| *key).collect();
            let values: Vec<&AnyObject> = pairs.iter().map(|(_, own)| own.as_ref()).collect();
            NSDictionary::<NSString, AnyObject>::from_slices(&keys.ok_or_else(refused)?, &values)
        };
        // SAFETY: адрес файла и настройки действительны, значения настроек
        // имеют описанные выше типы.
        let own = unsafe {
            AVAudioRecorder::initWithURL_settings_error(AVAudioRecorder::alloc(), &url, &settings)
        };
        let own = own.map_err(|error| {
            let reason = error.localizedDescription();
            MediaError::Refused(reason.to_string())
        })?;
        let recorder = Self { own, path };
        // SAFETY: запись создана выше и ничего ещё не записывает.
        let is_started = unsafe {
            recorder
                .own
                .recordForDuration((LONGEST_MINUTES * 60) as f64)
        };
        is_started.then_some(recorder).ok_or_else(refused)
    }

    pub fn finish(self) -> Result<Sound, MediaError> {
        // SAFETY: остановка разрешена в любом состоянии, она закрывает файл.
        unsafe { self.own.stop() };
        let bytes = std::fs::read(&self.path);
        let bytes = bytes.map_err(|error| MediaError::Refused(error.to_string()))?;
        Sound::from_wav(&bytes).ok_or_else(|| MediaError::Refused(String::new()))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // SAFETY: остановка разрешена в любом состоянии, она закрывает файл.
        unsafe { self.own.stop() };
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Без разрешения система отдаёт тишину, поэтому оно проверяется до записи.
fn allowed() -> Result<(), MediaError> {
    // SAFETY: постоянная строка AVFoundation.
    let Some(kind) = (unsafe { AVMediaTypeAudio }) else {
        return Err(MediaError::Refused(String::new()));
    };
    // SAFETY: вид записи — звук, метод его поддерживает.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(kind) } {
        AVAuthorizationStatus::Authorized => Ok(()),
        AVAuthorizationStatus::NotDetermined => {
            // Ответ придёт позже, запись пользователь начнёт сам.
            let done = RcBlock::new(|_: Bool| {});
            // SAFETY: блок ничего не захватывает и может вызываться из любого
            // потока. Причина доступа указана в Info.plist.
            unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(kind, &done) };
            Err(MediaError::Asked)
        }
        _ => Err(MediaError::Denied),
    }
}
