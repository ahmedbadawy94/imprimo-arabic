//! macOS: PDFs opened from Finder ("Open With", double-click when Imprimo is the default)
//! or dropped on the Dock icon arrive as `application:openURLs:` on the app delegate.
//! winit does not forward it, so the method is added to winit's delegate class.

use std::ffi::{c_char, CStr};
use std::sync::Mutex;

use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::{class, msg_send, sel};

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

extern "C-unwind" fn open_urls(_this: *mut AnyObject, _cmd: Sel, _app: *mut AnyObject, urls: *mut AnyObject) {
    if urls.is_null() {
        return;
    }
    // SAFETY: AppKit calls this on the main thread with an NSArray of NSURL
    unsafe {
        let n: usize = msg_send![&*urls, count];
        for i in 0..n {
            let url: *mut AnyObject = msg_send![&*urls, objectAtIndex: i];
            if url.is_null() {
                continue;
            }
            let path: *mut AnyObject = msg_send![&*url, path];
            if path.is_null() {
                continue;
            }
            let c: *const c_char = msg_send![&*path, UTF8String];
            if !c.is_null() {
                if let Ok(mut p) = PENDING.lock() {
                    p.push(CStr::from_ptr(c).to_string_lossy().into_owned());
                }
            }
        }
    }
    deliver();
}

/// Opens what arrived – later if the window is not ready yet.
fn deliver() {
    let _ = slint::invoke_from_event_loop(|| {
        let Some(ui) = crate::main_ui() else { return };
        let paths = PENDING.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
        if paths.is_empty() {
            return;
        }
        if crate::app::with_app(|a| a.drop_files(&ui, paths.clone())).is_none() {
            // the app is busy (a native dialog): try again in a moment
            if let Ok(mut p) = PENDING.lock() {
                p.extend(paths);
            }
            slint::Timer::single_shot(std::time::Duration::from_millis(300), deliver);
        }
    });
}

/// Call after the main window exists (winit's application delegate is set then).
pub fn install() {
    // SAFETY: main thread, before the event loop runs; adds one method to the delegate class
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if app.is_null() {
            return;
        }
        let delegate: *mut AnyObject = msg_send![&*app, delegate];
        if delegate.is_null() {
            eprintln!("open files: no application delegate");
            return;
        }
        let cls = objc2::ffi::object_getClass(delegate) as *mut AnyClass;
        let imp: objc2::runtime::Imp = std::mem::transmute(open_urls as extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject));
        let ok = objc2::ffi::class_addMethod(cls, sel!(application:openURLs:), imp, c"v@:@@".as_ptr());
        if !ok.as_bool() && std::env::var_os("IMPRIMO_TIMING").is_some() {
            eprintln!("open files: method already there");
        }
    }
}
