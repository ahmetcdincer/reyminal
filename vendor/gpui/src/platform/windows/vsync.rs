use std::{
    sync::{Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use util::ResultExt;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo},
    System::Performance::QueryPerformanceFrequency,
};

static QPC_TICKS_PER_SECOND: LazyLock<u64> = LazyLock::new(|| {
    let mut frequency = 0;
    // On systems that run Windows XP or later, the function will always succeed and
    // will thus never return zero.
    unsafe { QueryPerformanceFrequency(&mut frequency).unwrap() };
    frequency as u64
});

// --- Reyminal yaması: talep üzerine kare -------------------------------------
//
// Özgün GPUI, ekranda değişiklik olmasa da her vsync'te (saniyede 60-144 kez)
// tüm pencereleri geçersiz kılar. Bu yama, vsync iş parçacığını yalnızca bir
// pencere kirlendiğinde (yeniden çizim gerektiğinde) ya da bir sonraki kare için
// geri çağrı istendiğinde uyandırır. Son talepten sonra `FRAME_KEEP_ALIVE` boyunca
// vsync hızında çalışmaya devam eder (GPUI'nin girdi sonrası 1 sn sunum mantığıyla
// uyumlu), sonra uyur. Boştayken CPU kullanımı sıfıra iner.

/// Son kare talebinden sonra vsync döngüsünün açık kalacağı süre.
const FRAME_KEEP_ALIVE: Duration = Duration::from_secs(1);
/// Hiç talep yokken GPU aygıt kaybı denetimi için uyanma aralığı.
const IDLE_WAKE_INTERVAL: Duration = Duration::from_secs(5);

static FRAME_DEMAND: LazyLock<(Mutex<Option<Instant>>, Condvar)> =
    LazyLock::new(|| (Mutex::new(None), Condvar::new()));

/// Bir sonraki vsync'te pencerelerin yeniden çizilmesini ister.
pub(crate) fn request_vsync_frames() {
    let (deadline, condvar) = &*FRAME_DEMAND;
    let mut deadline = deadline.lock().unwrap_or_else(|e| e.into_inner());
    let was_idle = deadline.is_none_or(|d| Instant::now() >= d);
    *deadline = Some(Instant::now() + FRAME_KEEP_ALIVE);
    if was_idle {
        condvar.notify_one();
    }
}

/// Kare talebi gelene kadar (ya da `IDLE_WAKE_INTERVAL` dolana kadar) bekler.
pub(crate) fn wait_for_frame_demand() {
    let (deadline, condvar) = &*FRAME_DEMAND;
    let mut guard = deadline.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if guard.is_some_and(|d| Instant::now() < d) {
            return;
        }
        let (next, timeout) = condvar
            .wait_timeout(guard, IDLE_WAKE_INTERVAL)
            .unwrap_or_else(|e| e.into_inner());
        guard = next;
        if timeout.timed_out() {
            return;
        }
    }
}
// --- Reyminal yaması sonu -----------------------------------------------------

const VSYNC_INTERVAL_THRESHOLD: Duration = Duration::from_millis(1);
const DEFAULT_VSYNC_INTERVAL: Duration = Duration::from_micros(16_666); // ~60Hz

pub(crate) struct VSyncProvider {
    interval: Duration,
    f: Box<dyn Fn() -> bool>,
}

impl VSyncProvider {
    pub(crate) fn new() -> Self {
        let interval = get_dwm_interval()
            .context("Failed to get DWM interval")
            .log_err()
            .unwrap_or(DEFAULT_VSYNC_INTERVAL);
        let f = Box::new(|| unsafe { DwmFlush().is_ok() });
        Self { interval, f }
    }

    pub(crate) fn wait_for_vsync(&self) {
        let vsync_start = Instant::now();
        let wait_succeeded = (self.f)();
        let elapsed = vsync_start.elapsed();
        // DwmFlush and DCompositionWaitForCompositorClock returns very early
        // instead of waiting until vblank when the monitor goes to sleep or is
        // unplugged (nothing to present due to desktop occlusion). We use 1ms as
        // a threshold for the duration of the wait functions and fallback to
        // Sleep() if it returns before that. This could happen during normal
        // operation for the first call after the vsync thread becomes non-idle,
        // but it shouldn't happen often.
        if !wait_succeeded || elapsed < VSYNC_INTERVAL_THRESHOLD {
            log::trace!("VSyncProvider::wait_for_vsync() took less time than expected");
            std::thread::sleep(self.interval);
        }
    }
}

fn get_dwm_interval() -> Result<Duration> {
    let mut timing_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing_info) }?;
    let interval = retrieve_duration(timing_info.qpcRefreshPeriod, *QPC_TICKS_PER_SECOND);
    // Check for interval values that are impossibly low. A 29 microsecond
    // interval was seen (from a qpcRefreshPeriod of 60).
    if interval < VSYNC_INTERVAL_THRESHOLD {
        Ok(retrieve_duration(
            timing_info.rateRefresh.uiDenominator as u64,
            timing_info.rateRefresh.uiNumerator as u64,
        ))
    } else {
        Ok(interval)
    }
}

#[inline]
fn retrieve_duration(counts: u64, ticks_per_second: u64) -> Duration {
    let ticks_per_microsecond = ticks_per_second / 1_000_000;
    Duration::from_micros(counts / ticks_per_microsecond)
}
