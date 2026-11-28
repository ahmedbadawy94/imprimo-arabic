//! Native message boxes and file dialogs (rfd).

use imprimo_core::i18n::t;
use imprimo_core::APP_NAME;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

fn dlg(level: MessageLevel, text: &str) -> MessageDialog {
    MessageDialog::new().set_level(level).set_title(APP_NAME).set_description(text)
}

pub fn info(text: &str) {
    dlg(MessageLevel::Info, text).set_buttons(MessageButtons::Ok).show();
}

pub fn warn(text: &str) {
    dlg(MessageLevel::Warning, text).set_buttons(MessageButtons::Ok).show();
}

pub fn error(text: &str) {
    dlg(MessageLevel::Error, text).set_buttons(MessageButtons::Ok).show();
}

/// Yes / No question.
pub fn ask(text: &str) -> bool {
    let yes = t("yes");
    let no = t("no");
    let r = dlg(MessageLevel::Info, text).set_buttons(MessageButtons::OkCancelCustom(yes.clone(), no)).show();
    matches!(r, MessageDialogResult::Ok | MessageDialogResult::Yes) || r == MessageDialogResult::Custom(yes)
}

/// A warning with two named buttons; true = the first one.
pub fn confirm(text: &str, yes: &str, no: &str) -> bool {
    let r = dlg(MessageLevel::Warning, text).set_buttons(MessageButtons::OkCancelCustom(yes.into(), no.into())).show();
    r == MessageDialogResult::Custom(yes.into()) || r == MessageDialogResult::Ok
}

/// Three buttons; returns 1, 2 or 0 (the third / closed).
pub fn three(text: &str, a: &str, b: &str, c: &str) -> i32 {
    let r = dlg(MessageLevel::Info, text).set_buttons(MessageButtons::YesNoCancelCustom(a.into(), b.into(), c.into())).show();
    match r {
        MessageDialogResult::Custom(s) if s == a => 1,
        MessageDialogResult::Custom(s) if s == b => 2,
        MessageDialogResult::Yes => 1,
        MessageDialogResult::No => 2,
        _ => 0,
    }
}

pub fn open_pdf(title: &str, dir: &str) -> Option<String> {
    crate::dialogs::file(|| rfd::FileDialog::new()
        .set_title(title)
        .set_directory(dir)
        .add_filter(t("pdf_open_filter").split('(').next().unwrap_or("PDF").trim(), &["pdf", "PDF"])
        .pick_file())
        .map(|p| p.to_string_lossy().into_owned())
}

pub fn open_pdfs(title: &str, dir: &str) -> Vec<String> {
    crate::dialogs::file(|| rfd::FileDialog::new()
        .set_title(title)
        .set_directory(dir)
        .add_filter("PDF", &["pdf", "PDF"])
        .pick_files())
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

thread_local! {
    static FILE_DIALOG_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Every open/save/folder dialog goes through here: one at a time (a second click while
/// one is open does nothing), and a failure inside the system dialog (macOS once returned
/// no panel) becomes a message instead of a crash.
pub fn file<R>(f: impl FnOnce() -> Option<R>) -> Option<R> {
    if FILE_DIALOG_OPEN.with(|o| o.replace(true)) {
        return None;
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    FILE_DIALOG_OPEN.with(|o| o.set(false));
    match r {
        Ok(v) => v,
        Err(_) => {
            let _ = slint::invoke_from_event_loop(|| {
                let _ = std::panic::catch_unwind(|| warn(&t("file_dialog_failed")));
            });
            None
        }
    }
}
