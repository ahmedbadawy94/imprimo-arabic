//! Unexpected errors (Rust panics): written to a log, shown to the user, the app keeps running.
//! A panic must not unwind into the native event loop (macOS aborts the whole app then),
//! so every app callback runs inside `guard` (see `app::with_app`).

use std::io::Write;
use std::sync::Mutex;

static LAST: Mutex<Option<String>> = Mutex::new(None);

/// The log file: next to settings.json (…/sk.Imprimo.Imprimo/imprimo-error.log).
pub fn log_path() -> Option<std::path::PathBuf> {
    config_dir().map(|d| d.join("imprimo-error.log"))
}

/// Settings and log folder. Debug builds take IMPRIMO_CONFIG_DIR, so test runs and
/// screenshots never touch the user's own settings.
pub fn config_dir() -> Option<std::path::PathBuf> {
    if cfg!(debug_assertions) {
        if let Some(d) = std::env::var_os("IMPRIMO_CONFIG_DIR") {
            return Some(std::path::PathBuf::from(d));
        }
    }
    directories::ProjectDirs::from("sk", "Imprimo", "Imprimo").map(|d| d.config_dir().to_path_buf())
}

/// The last error of this session (for Help → Report a problem…).
pub fn last() -> Option<String> {
    LAST.lock().ok().and_then(|l| l.clone())
}

pub fn install() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "?".into());
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let text = format!("{} {} (Rust): {msg}\n  at {place}", imprimo_core::APP_NAME, imprimo_core::VERSION);
        if let Some(p) = log_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
                let _ = writeln!(f, "{}\n{text}\n", chrono_now());
            }
        }
        if let Ok(mut l) = LAST.lock() {
            *l = Some(text);
        }
        default(info);
    }));
}

/// Seconds since 1970 – good enough to order the log entries without a date crate.
fn chrono_now() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("--- unix time {s}")
}

/// Runs `f`; a panic inside becomes an error message instead of a crash.
pub fn guard<R>(f: impl FnOnce() -> R) -> Option<R> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => Some(r),
        Err(_) => {
            let text = last().unwrap_or_default();
            // after the app borrow is released (the dialog runs its own event loop)
            let _ = slint::invoke_from_event_loop(move || {
                crate::dialogs::error(&format!(
                    "{}\n\n{text}\n\n{}",
                    imprimo_core::i18n::t("unexpected_error"),
                    imprimo_core::i18n::t("report_after_crash")
                ));
            });
            None
        }
    }
}
