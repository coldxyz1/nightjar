//! English and Hungarian, side by side where they're used.

use std::sync::atomic::{AtomicBool, Ordering};

static HUNGARIAN: AtomicBool = AtomicBool::new(false);

pub fn set_hungarian(on: bool) {
    HUNGARIAN.store(on, Ordering::Relaxed);
}

pub fn t<T>(english: T, hungarian: T) -> T {
    if HUNGARIAN.load(Ordering::Relaxed) { hungarian } else { english }
}

pub fn system_is_hungarian() -> bool {
    #[cfg(windows)]
    {
        // SAFETY: takes nothing and returns a number.
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        id & 0x3ff == 0x0e
    }
    #[cfg(not(windows))]
    std::env::var("LANG").is_ok_and(|l| l.starts_with("hu"))
}

pub fn songs(n: usize) -> String {
    match n {
        1 => t("1 song", "1 szám").into(),
        n => t(format!("{n} songs"), format!("{n} szám")),
    }
}
