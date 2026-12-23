//! Проигрывание через Media Foundation. Кадры система рисует в наш растр.

use std::path::Path;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory,
    WICBitmapCacheOnLoad,
};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory,
    IMFMediaEngineNotify, IMFMediaEngineNotify_Impl, MF_MEDIA_ENGINE_AUDIOONLY,
    MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION, MFCreateAttributes,
    MFSTARTUP_FULL, MFShutdown, MFStartup,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::{BSTR, implement};

use crate::playback::{fitted, frame};
use crate::{Frame, MediaError, State};

/// `DXGI_FORMAT_B8G8R8A8_UNORM`.
const BGRA: u32 = 87;
/// `HAVE_CURRENT_DATA`: первый кадр уже есть.
const HAS_FRAME: u16 = 2;

/// Media Foundation требует получателя событий. Состояние мы спрашиваем сами.
#[implement(IMFMediaEngineNotify)]
struct Notify;

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, _: u32, _: usize, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Закрывает Media Foundation после всех её объектов.
struct Service;

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: вызов парный к удачному `MFStartup`.
        let _ = unsafe { MFShutdown() };
    }
}

pub(crate) struct Player {
    own: IMFMediaEngine,
    /// Растр кадра, его ширина и высота.
    canvas: Option<(IWICBitmap, u32, u32)>,
    is_video: bool,
    /// Время последнего кадра.
    shown: Option<i64>,
    /// Последним: поля уничтожаются по порядку.
    _service: Service,
}

impl Player {
    pub fn open(path: &Path, is_video: bool, _: Option<(u32, u32)>) -> Result<Self, MediaError> {
        let text = path.to_str();
        let text = text.ok_or_else(|| MediaError::Refused(String::new()))?;
        // SAFETY: обычный порядок запуска Media Foundation. Все указатели
        // ведут на живые локальные значения. Поток окна уже в однопоточной
        // модели COM, повторная просьба о ней безвредна.
        let (own, service) = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(refused)?;
            (engine(is_video, text).map_err(refused), Service)
        };
        Ok(Self {
            own: own?,
            canvas: None,
            is_video,
            shown: None,
            _service: service,
        })
    }

    pub fn play(&mut self) -> Result<(), MediaError> {
        // SAFETY: проигрыватель жив и ещё не закрыт.
        unsafe { self.own.Play() }.map_err(refused)
    }

    pub fn pause(&mut self) {
        // SAFETY: то же, что в `play`.
        let _ = unsafe { self.own.Pause() };
    }

    pub fn seek(&mut self, time: f64) -> Result<(), MediaError> {
        self.shown = None;
        // SAFETY: то же, что в `play`.
        unsafe { self.own.SetCurrentTime(time) }.map_err(refused)
    }

    pub fn set_volume(&mut self, volume: f32) {
        // SAFETY: то же, что в `play`.
        let _ = unsafe { self.own.SetVolume(f64::from(volume)) };
    }

    pub fn state(&mut self) -> State {
        // SAFETY: то же, что в `play`.
        unsafe {
            match () {
                // Ошибка есть, только если файл не прочитан.
                () if self.own.GetError().is_ok() => State::Failed,
                () if self.own.GetReadyState() < HAS_FRAME => State::Opening,
                () if self.own.IsEnded().as_bool() => State::Over,
                () if self.own.IsPaused().as_bool() => State::Paused,
                () => State::Running,
            }
        }
    }

    pub fn position(&self) -> f64 {
        // SAFETY: то же, что в `play`.
        unsafe { self.own.GetCurrentTime() }
    }

    pub fn duration(&self) -> Option<f64> {
        // SAFETY: то же, что в `play`. Пока файл не открыт, это не число.
        Some(unsafe { self.own.GetDuration() })
    }

    pub fn frame(&mut self) -> Option<Frame> {
        if !self.is_video {
            return None;
        }
        // SAFETY: то же, что в `play`.
        let time = unsafe {
            if self.own.GetReadyState() < HAS_FRAME {
                return None;
            }
            self.own.OnVideoStreamTick().ok()?
        };
        if self.shown == Some(time) {
            return None;
        }
        if self.canvas.is_none() {
            self.canvas = Some(self.canvas().ok()?);
        }
        let (canvas, width, height) = self.canvas.as_ref()?;
        let place = RECT {
            left: 0,
            top: 0,
            right: *width as i32,
            bottom: *height as i32,
        };
        let stride = *width * 4;
        let mut bytes = vec![0; (stride * *height) as usize];
        // SAFETY: растр создан с этим размером, буфер вмещает все его строки.
        unsafe {
            let blit = self
                .own
                .TransferVideoFrame(canvas, None, &raw const place, None);
            blit.ok()?;
            canvas
                .CopyPixels(std::ptr::null(), stride, &mut bytes)
                .ok()?;
        }
        self.shown = Some(time);
        let size = (*width as usize, *height as usize);
        Some(frame(&bytes, stride as usize, size))
    }

    /// Растр по размеру кадра.
    fn canvas(&self) -> windows::core::Result<(IWICBitmap, u32, u32)> {
        let (mut width, mut height) = (0, 0);
        // SAFETY: указатели ведут на живые локальные значения, вид точек —
        // постоянная WIC.
        unsafe {
            self.own
                .GetNativeVideoSize(Some(&raw mut width), Some(&raw mut height))?;
            let (width, height) = fitted((width, height));
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let format = GUID_WICPixelFormat32bppPBGRA;
            let format = &raw const format;
            let canvas = factory.CreateBitmap(width, height, format, WICBitmapCacheOnLoad)?;
            Ok((canvas, width, height))
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: после закрытия проигрыватель больше не используется.
        let _ = unsafe { self.own.Shutdown() };
    }
}

/// # Safety
///
/// COM и Media Foundation уже запущены в этом потоке.
unsafe fn engine(is_video: bool, path: &str) -> windows::core::Result<IMFMediaEngine> {
    // SAFETY: по условию функции. Указатель ведёт на живое локальное значение.
    unsafe {
        let mut settings: Option<IMFAttributes> = None;
        MFCreateAttributes(&raw mut settings, 2)?;
        let settings = settings.ok_or_else(windows::core::Error::empty)?;
        let notify: IMFMediaEngineNotify = Notify.into();
        settings.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
        let mut flags = MF_MEDIA_ENGINE_AUDIOONLY.0 as u32;
        if is_video {
            settings.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, BGRA)?;
            flags = 0;
        }
        let factory: IMFMediaEngineClassFactory =
            CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
        let own = factory.CreateInstance(flags, &settings)?;
        own.SetSource(&BSTR::from(path))?;
        Ok(own)
    }
}

fn refused(error: windows::core::Error) -> MediaError {
    MediaError::Refused(error.message())
}
