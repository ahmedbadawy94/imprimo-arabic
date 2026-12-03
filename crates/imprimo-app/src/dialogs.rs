//! Native message boxes and file dialogs (rfd).

use imprimo_core::i18n::t;
use imprimo_core::APP_NAME;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

fn dlg(level: MessageLevel, text: &str) -> Dlg {
    Dlg(MessageDialog::new().set_level(level).set_title(APP_NAME).set_description(text))
}

/// A message box that belongs to Imprimo's window on Windows: always in front of it and
/// modal (without an owner it could open behind the window – Imprimo then seemed stuck).
struct Dlg(MessageDialog);

impl Dlg {
    fn set_buttons(self, b: MessageButtons) -> Dlg {
        Dlg(self.0.set_buttons(b))
    }

    fn show(self) -> MessageDialogResult {
        #[cfg(windows)]
        if let Some(owner) = Owner::main() {
            return self.0.set_parent(&owner).show();
        }
        self.0.show()
    }
}

/// The main window's handle, copied out of winit (the dialog runs its own message loop, so
/// winit's window must not stay borrowed meanwhile).
#[cfg(windows)]
struct Owner(slint::winit_030::winit::raw_window_handle::RawWindowHandle);

#[cfg(windows)]
impl Owner {
    /// The handle is remembered: a dialog opened when the work of another thread finishes
    /// (saving) did not always get it from winit, and then opened behind the window.
    fn main() -> Option<Owner> {
        use slint::winit_030::winit::raw_window_handle::HasWindowHandle;
        use slint::winit_030::WinitWindowAccessor;
        use slint::ComponentHandle;
        let fresh = crate::main_ui().and_then(|ui| ui.window().with_winit_window(|w| w.window_handle().ok().map(|h| h.as_raw())).flatten());
        if let Some(h) = fresh {
            OWNER.with(|o| o.set(Some(h)));
            return Some(Owner(h));
        }
        let kept = OWNER.with(|o| o.get());
        if kept.is_none() {
            crate::crash::diag("dialog without an owner window");
        }
        kept.map(Owner)
    }
}

#[cfg(windows)]
thread_local! {
    static OWNER: std::cell::Cell<Option<slint::winit_030::winit::raw_window_handle::RawWindowHandle>> = const { std::cell::Cell::new(None) };
}

/// Windows: remembers the main window's handle once it exists (see `Owner::main`).
pub fn remember_owner() {
    #[cfg(windows)]
    let _ = Owner::main();
}

#[cfg(windows)]
impl slint::winit_030::winit::raw_window_handle::HasWindowHandle for Owner {
    fn window_handle(&self) -> Result<slint::winit_030::winit::raw_window_handle::WindowHandle<'_>, slint::winit_030::winit::raw_window_handle::HandleError> {
        // SAFETY: the main window lives as long as the app, longer than any dialog
        Ok(unsafe { slint::winit_030::winit::raw_window_handle::WindowHandle::borrow_raw(self.0) })
    }
}

#[cfg(windows)]
impl slint::winit_030::winit::raw_window_handle::HasDisplayHandle for Owner {
    fn display_handle(&self) -> Result<slint::winit_030::winit::raw_window_handle::DisplayHandle<'_>, slint::winit_030::winit::raw_window_handle::HandleError> {
        Ok(slint::winit_030::winit::raw_window_handle::DisplayHandle::windows())
    }
}

/// A notice on a card in Imprimo's window (it cannot open behind the window, and it looks
/// the same on every system). One card at a time: the others wait in a queue.
pub fn info(text: &str) {
    note(0, text);
}

pub fn warn(text: &str) {
    note(2, text);
}

pub fn error(text: &str) {
    note(3, text);
}

/// The system's own message box: for a crash, when Imprimo's window may no longer work.
pub fn native_error(text: &str) {
    dlg(MessageLevel::Error, text).set_buttons(MessageButtons::Ok).show();
}

thread_local! {
    static NOTES: std::cell::RefCell<std::collections::VecDeque<(i32, String)>> = const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

/// Level: 0 information, 1 done, 2 warning, 3 error. Shown after the current callback ends
/// (the app is not borrowed then), also when it comes from another thread.
fn note(level: i32, text: &str) {
    let text = text.to_string();
    let shown = slint::invoke_from_event_loop(move || {
        NOTES.with(|q| q.borrow_mut().push_back((level, text)));
        show_next();
    });
    if shown.is_err() {
        crate::crash::diag("notice without an event loop");
    }
}

/// Shows the first waiting notice unless a card is open already.
fn show_next() {
    let Some(ui) = crate::main_ui() else {
        // no window (yet / any more): the system message box
        while let Some((level, text)) = NOTES.with(|q| q.borrow_mut().pop_front()) {
            let l = match level {
                3 => MessageLevel::Error,
                2 => MessageLevel::Warning,
                _ => MessageLevel::Info,
            };
            dlg(l, &text).set_buttons(MessageButtons::Ok).show();
        }
        return;
    };
    let g = slint::ComponentHandle::global::<crate::NoteDlg>(&ui);
    if g.get_open() {
        return;
    }
    let Some((level, text)) = NOTES.with(|q| q.borrow_mut().pop_front()) else { return };
    let (title, detail, rest) = split_note(&text);
    g.set_level(level);
    g.set_title(title.into());
    g.set_detail(detail.into());
    g.set_text(rest.into());
    g.set_full(text.into());
    g.set_copied(false);
    g.set_open(true);
}

/// The card was closed: the next notice, if any.
pub fn note_closed() {
    if let Some(ui) = crate::main_ui() {
        slint::ComponentHandle::global::<crate::NoteDlg>(&ui).set_open(false);
    }
    show_next();
}

/// Title, detail (file names, the error) and the remaining text of a message. A first line
/// ending with ":" or "?" is the title; after a ":" title the next paragraph is the detail.
fn split_note(text: &str) -> (String, String, String) {
    let text = text.trim();
    let Some((first, rest)) = text.split_once('\n') else {
        return (String::new(), String::new(), text.to_string());
    };
    let first = first.trim();
    let rest = rest.trim_start_matches('\n');
    if first.ends_with(':') {
        let (detail, after) = rest.split_once("\n\n").unwrap_or((rest, ""));
        (first.to_string(), detail.trim().to_string(), after.trim().to_string())
    } else if first.ends_with('?') {
        (first.to_string(), String::new(), rest.trim().to_string())
    } else {
        (String::new(), String::new(), text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::split_note;

    #[test]
    fn notes_split_into_title_detail_and_text() {
        let s = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(split_note("Najprv vyber priečinok."), s("", "", "Najprv vyber priečinok."));
        assert_eq!(split_note("Uloženie zlyhalo:\nPermission denied"), s("Uloženie zlyhalo:", "Permission denied", ""));
        assert_eq!(split_note("Súbory už existujú:\n\na.pdf\nb.pdf\n\nPrepísať?"), s("Súbory už existujú:", "a.pdf\nb.pdf", "Prepísať?"));
        assert_eq!(split_note("Zavrieť x.pdf?\n\nNastavenia sa stratia."), s("Zavrieť x.pdf?", "", "Nastavenia sa stratia."));
        assert_eq!(split_note("Jedna veta.\n\nDruhá veta."), s("", "", "Jedna veta.\n\nDruhá veta."));
    }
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
    crate::dialogs::file(|d| d
        .set_title(title)
        .set_directory(dir)
        .add_filter(t("pdf_open_filter").split('(').next().unwrap_or("PDF").trim(), &["pdf", "PDF"])
        .pick_file())
        .map(|p| p.to_string_lossy().into_owned())
}

pub fn open_pdfs(title: &str, dir: &str) -> Vec<String> {
    crate::dialogs::file(|d| d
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
pub fn file<R>(f: impl FnOnce(rfd::FileDialog) -> Option<R>) -> Option<R> {
    if FILE_DIALOG_OPEN.with(|o| o.replace(true)) {
        return None;
    }
    // Windows: the dialog belongs to Imprimo's window (in front of it, never behind)
    #[allow(unused_mut)]
    let mut base = rfd::FileDialog::new();
    #[cfg(windows)]
    if let Some(owner) = Owner::main() {
        base = base.set_parent(&owner);
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(base)));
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
