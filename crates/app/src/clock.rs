//! The local date and time, and the screen's clock.

#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub year: u16,
    pub month: u8,
    pub hour: u8,
}

pub fn now() -> Local {
    #[cfg(windows)]
    {
        // SAFETY: it only fills in the structure it's given.
        let t = unsafe {
            let mut t = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
            t
        };
        Local { year: t.wYear, month: t.wMonth as u8, hour: t.wHour as u8 }
    }
    // Only for trying the app on other systems, so UTC will do.
    #[cfg(not(windows))]
    {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let days = (s / 86_400) as i64 + 719_468;
        let era = days / 146_097;
        let doe = days - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        Local {
            year: (yoe + era * 400 + (month <= 2) as i64) as u16,
            month: month as u8,
            hour: (s / 3600 % 24) as u8,
        }
    }
}

/// When the screen last refreshed and how often it does, if the system can tell.
pub fn screen() -> Option<(std::time::Instant, std::time::Duration)> {
    #[cfg(windows)]
    {
        use std::time::{Duration, Instant};
        use windows_sys::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
        use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
        let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
        let (mut count, mut rate) = (0i64, 0i64);
        // SAFETY: each only fills in what it's given, and the size of the structure is set.
        let ok = unsafe {
            DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut t) >= 0
                && QueryPerformanceFrequency(&mut rate) != 0
                && QueryPerformanceCounter(&mut count) != 0
        };
        let now = Instant::now();
        let (period, tick) = (t.qpcRefreshPeriod, t.qpcVBlank);
        if !ok || rate <= 0 || period == 0 {
            return None;
        }
        // The refresh it names can be the next one, so go back to one that's certainly over.
        let ago = (i128::from(count) - i128::from(tick)).rem_euclid(i128::from(period));
        let time = |n: f64| Duration::from_secs_f64(n / rate as f64);
        Some((now.checked_sub(time(ago as f64))?, time(period as f64)))
    }
    #[cfg(not(windows))]
    None
}
