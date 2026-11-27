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

/// The title bar in the colour of Imprimo's top bar (no grey strip above the app):
/// transparent title bar, window background = Theme.panel. Called at start and whenever
/// the panel colour changes (light / dark).
pub fn titlebar(ui: &crate::AppWindow) {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    use slint::ComponentHandle;
    let c = ui.global::<crate::Theme>().get_panel();
    let dark = ui.global::<crate::Theme>().get_dark();
    // the native window appears only once the event loop runs: try again shortly
    if ui.window().with_winit_window(|_| ()).is_none() {
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(50), move || {
            if let Some(ui) = w.upgrade() {
                titlebar(&ui);
            }
        });
        return;
    }
    let (r, g, b) = (c.red() as f64 / 255.0, c.green() as f64 / 255.0, c.blue() as f64 / 255.0);
    ui.window().with_winit_window(|w| {
        let Ok(h) = w.window_handle() else { return };
        let RawWindowHandle::AppKit(a) = h.as_raw() else { return };
        let view = a.ns_view.as_ptr() as *mut AnyObject;
        // SAFETY: on the main thread, with the NSView winit gave us
        unsafe {
            let win: *mut AnyObject = msg_send![&*view, window];
            if win.is_null() {
                return;
            }
            let _: () = msg_send![&*win, setTitlebarAppearsTransparent: objc2::runtime::Bool::YES];
            // the window's light / dark look (title text, traffic lights) as Imprimo shows it
            let name: &[u8] = if dark { b"NSAppearanceNameDarkAqua\0" } else { b"NSAppearanceNameAqua\0" };
            let ns: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: name.as_ptr() as *const c_char];
            if !ns.is_null() {
                let ap: *mut AnyObject = msg_send![class!(NSAppearance), appearanceNamed: ns];
                if !ap.is_null() {
                    let _: () = msg_send![&*win, setAppearance: ap];
                    // the menus too, so their icons (drawn for light or dark) match
                    let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                    if !app.is_null() {
                        let _: () = msg_send![&*app, setAppearance: ap];
                    }
                }
            }
            let col: *mut AnyObject = msg_send![class!(NSColor), colorWithSRGBRed: r, green: g, blue: b, alpha: 1.0f64];
            if !col.is_null() {
                let _: () = msg_send![&*win, setBackgroundColor: col];
            }
        }
    });
}

/// The Dock icon follows the accent colour: violet (as in the app bundle) or the white
/// cross for blue. Only the running app's Dock icon changes; Finder keeps the bundle icon.
pub fn dock_icon(blue: bool) {
    static VIOLET: &[u8] = include_bytes!("../assets/dock-violet.png");
    static WHITE: &[u8] = include_bytes!("../assets/dock-white.png");
    let bytes = if blue { WHITE } else { VIOLET };
    // SAFETY: main thread; NSData copies the bytes, NSImage keeps the data
    unsafe {
        let data: *mut AnyObject = msg_send![class!(NSData), dataWithBytes: bytes.as_ptr() as *const std::ffi::c_void, length: bytes.len()];
        if data.is_null() {
            return;
        }
        let img: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let img: *mut AnyObject = msg_send![img, initWithData: data];
        if img.is_null() {
            return;
        }
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if !app.is_null() {
            let _: () = msg_send![&*app, setApplicationIconImage: img];
        }
        let _: () = msg_send![img, release];
    }
}
