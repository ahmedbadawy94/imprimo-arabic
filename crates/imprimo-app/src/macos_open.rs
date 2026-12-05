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

/// Quit from the Dock menu (or logging out): with unsaved work the window comes back and
/// the question shows on its card – Imprimo stays until it is answered. Without anything to
/// ask it closes at once, as before.
extern "C-unwind" fn should_terminate(_this: *mut AnyObject, _cmd: Sel, _app: *mut AnyObject) -> usize {
    const CANCEL: usize = 0;
    const NOW: usize = 1;
    let Some(ui) = crate::main_ui() else { return NOW };
    if crate::QUITTING.load(std::sync::atomic::Ordering::Relaxed) {
        return NOW;
    }
    match crate::app::with_app(|a| a.quit_asks()) {
        Some(false) => {
            crate::app::with_app(|a| crate::quit(a, &ui));
            NOW
        }
        Some(true) => {
            let w = slint::ComponentHandle::as_weak(&ui);
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ui) = w.upgrade() {
                    crate::app::with_app(|a| a.may_quit(&ui, crate::quit));
                }
            });
            CANCEL
        }
        // busy (a system dialog is open): stay
        None => CANCEL,
    }
}

/// A question on the card: the window comes out of the Dock and Imprimo to the front (the
/// Dock icon bounces if macOS does not let it come forward). A notice only bounces the icon
/// once while Imprimo is in the background.
pub fn attention(ui: &crate::AppWindow, question: bool) {
    // SAFETY: main thread; NSApplication / NSWindow messages
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if app.is_null() {
            return;
        }
        let active: objc2::runtime::Bool = msg_send![&*app, isActive];
        if question {
            if let Some(win) = ns_window(ui) {
                let mini: objc2::runtime::Bool = msg_send![&*win, isMiniaturized];
                if mini.as_bool() {
                    let _: () = msg_send![&*win, deminiaturize: std::ptr::null::<AnyObject>()];
                }
            }
            if !active.as_bool() {
                // NSCriticalRequest: bounces until Imprimo is in front
                let _: isize = msg_send![&*app, requestUserAttention: 0usize];
                let _: () = msg_send![&*app, activateIgnoringOtherApps: objc2::runtime::Bool::YES];
            }
        } else if !active.as_bool() {
            // NSInformationalRequest: one bounce
            let _: isize = msg_send![&*app, requestUserAttention: 10usize];
        }
    }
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
        let imp: objc2::runtime::Imp = std::mem::transmute(should_terminate as extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize);
        objc2::ffi::class_replaceMethod(cls, sel!(applicationShouldTerminate:), imp, c"Q@:@".as_ptr());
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

/// Menu icons as template images: the system draws them in the menu's own colour (light or
/// dark menu, dimmed when disabled), like the icons of macOS's own menus. Slint hands them
/// to the menu as plain pictures and rebuilds items when the menu changes, so this runs
/// again from a timer; it only touches images that are not templates yet.
pub fn template_menu_icons() {
    unsafe fn walk(menu: *mut AnyObject) {
        if menu.is_null() {
            return;
        }
        let n: isize = msg_send![&*menu, numberOfItems];
        for i in 0..n {
            let item: *mut AnyObject = msg_send![&*menu, itemAtIndex: i];
            if item.is_null() {
                continue;
            }
            let img: *mut AnyObject = msg_send![&*item, image];
            if !img.is_null() {
                let t: objc2::runtime::Bool = msg_send![&*img, isTemplate];
                if !t.as_bool() {
                    let _: () = msg_send![&*img, setTemplate: objc2::runtime::Bool::YES];
                    // re-set it, so an open menu redraws with the template colour
                    let _: () = msg_send![&*item, setImage: img];
                }
            }
            let sub: *mut AnyObject = msg_send![&*item, submenu];
            walk(sub);
        }
    }
    // SAFETY: main thread (Slint timer); NSApp and its menus are AppKit objects
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if app.is_null() {
            return;
        }
        let menu: *mut AnyObject = msg_send![&*app, mainMenu];
        walk(menu);
        if std::env::var_os("IMPRIMO_DEBUG_MENU").is_some() {
            unsafe fn count(menu: *mut AnyObject, c: &mut (u32, u32)) {
                if menu.is_null() {
                    return;
                }
                let n: isize = msg_send![&*menu, numberOfItems];
                for i in 0..n {
                    let item: *mut AnyObject = msg_send![&*menu, itemAtIndex: i];
                    let img: *mut AnyObject = msg_send![&*item, image];
                    if !img.is_null() {
                        c.0 += 1;
                        let t: objc2::runtime::Bool = msg_send![&*img, isTemplate];
                        if t.as_bool() {
                            c.1 += 1;
                        }
                    }
                    count(msg_send![&*item, submenu], c);
                }
            }
            let mut c = (0, 0);
            count(menu, &mut c);
            eprintln!("menu images: {} templates: {}", c.0, c.1);
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Pt {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Sz {
    w: f64,
    h: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    o: Pt,
    s: Sz,
}
// SAFETY: the same layout as CGPoint / CGSize / CGRect (64-bit)
unsafe impl objc2::encode::Encode for Pt {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl objc2::encode::Encode for Sz {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl objc2::encode::Encode for Rect {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("CGRect", &[Pt::ENCODING, Sz::ENCODING]);
}


/// Room the top bar keeps free for the traffic lights (logo starts here).
pub const LIGHTS_INSET: f32 = 84.0;
/// Height of Imprimo's top bar (main.slint), the traffic lights are centered on it.
const BAR: f64 = 46.0;

fn ns_window(ui: &crate::AppWindow) -> Option<*mut AnyObject> {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    use slint::ComponentHandle;
    ui.window()
        .with_winit_window(|w| {
            let h = w.window_handle().ok()?;
            let RawWindowHandle::AppKit(a) = h.as_raw() else { return None };
            let view = a.ns_view.as_ptr() as *mut AnyObject;
            // SAFETY: main thread, the NSView winit gave us
            let win: *mut AnyObject = unsafe { msg_send![&*view, window] };
            (!win.is_null()).then_some(win)
        })
        .flatten()
}

/// The system's traffic lights centered on Imprimo's top bar, 16 pt from the left
/// (AppKit puts them back at the top of its 28 pt title bar whenever it lays it out,
/// so this runs before every frame and only changes frames that moved).
pub fn place_lights(ui: &crate::AppWindow) {
    if let Some(win) = ns_window(ui) {
        place_lights_win(win);
    }
}

fn place_lights_win(win: *mut AnyObject) {
    // SAFETY: main thread; the standard buttons and their title bar views belong to the window
    unsafe {
        let close: *mut AnyObject = msg_send![&*win, standardWindowButton: 0usize];
        if close.is_null() {
            return;
        }
        let bar: *mut AnyObject = msg_send![&*close, superview];
        if bar.is_null() {
            return;
        }
        let container: *mut AnyObject = msg_send![&*bar, superview];
        if container.is_null() {
            return;
        }
        let wf: Rect = msg_send![&*win, frame];
        let cf: Rect = msg_send![&*container, frame];
        let want = Rect { o: Pt { x: cf.o.x, y: wf.s.h - BAR }, s: Sz { w: cf.s.w, h: BAR } };
        if (cf.s.h - BAR).abs() > 0.5 || (cf.o.y - want.o.y).abs() > 0.5 {
            let _: () = msg_send![&*container, setFrame: want];
        }
        let bf: Rect = msg_send![&*bar, frame];
        if (bf.s.h - BAR).abs() > 0.5 || bf.o.y.abs() > 0.5 {
            let r = Rect { o: Pt { x: bf.o.x, y: 0.0 }, s: Sz { w: bf.s.w, h: BAR } };
            let _: () = msg_send![&*bar, setFrame: r];
        }
        for i in 0..3usize {
            let b: *mut AnyObject = msg_send![&*win, standardWindowButton: i];
            if b.is_null() {
                continue;
            }
            let f: Rect = msg_send![&*b, frame];
            let p = Pt { x: 16.0 + 20.0 * i as f64, y: ((BAR - f.s.h) / 2.0).round() };
            if (f.o.x - p.x).abs() > 0.5 || (f.o.y - p.y).abs() > 0.5 {
                let _: () = msg_send![&*b, setFrameOrigin: p];
            }
        }
    }
}

/// System Settings → Desktop & Dock → “Double-click a window's title bar to”.
pub fn double_click_action() -> &'static str {
    // SAFETY: main thread; NSUserDefaults reads the global domain too
    unsafe {
        let d: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        if d.is_null() {
            return "toggle-maximize";
        }
        let key: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: c"AppleActionOnDoubleClick".as_ptr()];
        let v: *mut AnyObject = msg_send![&*d, stringForKey: key];
        if v.is_null() {
            return "toggle-maximize";
        }
        let c: *const c_char = msg_send![&*v, UTF8String];
        match CStr::from_ptr(c).to_str().unwrap_or("") {
            "Minimize" => "minimize",
            "None" => "none",
            _ => "toggle-maximize", // Maximize (zoom), Fill
        }
    }
}


static ORIG_DID_RESIZE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

extern "C-unwind" fn did_resize(this: *mut AnyObject, cmd: Sel, note: *mut AnyObject) {
    let orig = ORIG_DID_RESIZE.load(std::sync::atomic::Ordering::Relaxed);
    if orig != 0 {
        // SAFETY: the method winit had before, with the same signature
        let f: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) = unsafe { std::mem::transmute(orig) };
        f(this, cmd, note);
    }
    if !note.is_null() {
        // SAFETY: the notification's object is the window that resized
        let win: *mut AnyObject = unsafe { msg_send![&*note, object] };
        if !win.is_null() {
            place_lights_win(win);
        }
    }
}

/// The traffic lights go back to the top bar in the same moment AppKit moves them
/// (windowDidResize: of winit's window delegate), so they never jump on zoom or resize.
pub fn hook_resize(ui: &crate::AppWindow) {
    let Some(win) = ns_window(ui) else { return };
    // SAFETY: main thread; wraps one method of winit's delegate class, once
    unsafe {
        let d: *mut AnyObject = msg_send![&*win, delegate];
        if d.is_null() || ORIG_DID_RESIZE.load(std::sync::atomic::Ordering::Relaxed) != 0 {
            return;
        }
        let cls = objc2::ffi::object_getClass(d) as *mut AnyClass;
        let imp: objc2::runtime::Imp = std::mem::transmute(did_resize as extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject));
        let old = objc2::ffi::class_replaceMethod(cls, sel!(windowDidResize:), imp, c"v@:@".as_ptr());
        if let Some(old) = old {
            ORIG_DID_RESIZE.store(old as usize, std::sync::atomic::Ordering::Relaxed);
        }
    }
}


/// The pointer for turning a number, pointing `dir` × 45° clockwise from east (None: back to
/// the arrow). winit would show a custom pointer's pixels as points – twice as large and blurred
/// on Retina – so on macOS Imprimo draws it at 2× itself and hands AppKit a 24 × 24 pt picture,
/// sharp and as large as the system's own pointers (it follows the pointer size setting too).
/// The same drawing as `ui/icons/cursor-rotate-*.svg` (Windows, Linux).
pub fn rotate_cursor(dir: Option<usize>) {
    thread_local! {
        static CURSORS: std::cell::RefCell<[usize; 8]> = const { std::cell::RefCell::new([0; 8]) };
    }
    // SAFETY: main thread (pointer events); the cursors are kept for the app's life
    unsafe {
        let Some(k) = dir else {
            let c: *mut AnyObject = msg_send![class!(NSCursor), arrowCursor];
            let _: () = msg_send![c, set];
            return;
        };
        let k = k % 8;
        let mut cur = CURSORS.with(|c| c.borrow()[k]) as *mut AnyObject;
        if cur.is_null() {
            cur = make_rotate_cursor(k);
            CURSORS.with(|c| c.borrow_mut()[k] = cur as usize);
        }
        if !cur.is_null() {
            let _: () = msg_send![cur, set];
        }
    }
}

unsafe fn make_rotate_cursor(k: usize) -> *mut AnyObject {
    let Some(png) = draw_rotate_cursor(k, 2.0) else { return std::ptr::null_mut() };
    // SAFETY: (caller) main thread; NSData copies the bytes
    unsafe {
        let data: *mut AnyObject = msg_send![class!(NSData), dataWithBytes: png.as_ptr() as *const std::ffi::c_void, length: png.len()];
        if data.is_null() {
            return std::ptr::null_mut();
        }
        let img: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let img: *mut AnyObject = msg_send![img, initWithData: data];
        if img.is_null() {
            return std::ptr::null_mut();
        }
        let _: () = msg_send![img, setSize: Sz { w: 24.0, h: 24.0 }];
        let cur: *mut AnyObject = msg_send![class!(NSCursor), alloc];
        let cur: *mut AnyObject = msg_send![cur, initWithImage: img, hotSpot: Pt { x: 12.0, y: 12.0 }];
        let _: () = msg_send![img, release];
        cur
    }
}

/// The curved double arrow in a 24 × 24 box (PNG at `scale`): a thin black line and filled
/// heads with a white outline.
fn draw_rotate_cursor(k: usize, scale: f32) -> Option<Vec<u8>> {
    use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};
    let n = (24.0 * scale) as u32;
    let mut pm = Pixmap::new(n, n)?;
    let arc = {
        let mut pb = PathBuilder::new();
        pb.move_to(10.0, 5.0);
        pb.quad_to(17.5, 12.0, 10.0, 19.0);
        pb.finish()?
    };
    let heads = {
        let mut pb = PathBuilder::new();
        for h in [[(8.25, 3.36), (12.65, 3.92), (9.10, 7.72)], [(8.25, 20.64), (9.10, 16.28), (12.65, 20.08)]] {
            pb.move_to(h[0].0, h[0].1);
            pb.line_to(h[1].0, h[1].1);
            pb.line_to(h[2].0, h[2].1);
            pb.close();
        }
        pb.finish()?
    };
    let t = Transform::from_scale(scale, scale).pre_rotate_at(k as f32 * 45.0, 12.0, 12.0);
    for (rgb, line, head) in [(255u8, 3.5f32, 2.25f32), (0, 1.25, 0.5)] {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(rgb, rgb, rgb, 255));
        paint.anti_alias = true;
        let stroke = |w: f32| Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        pm.stroke_path(&arc, &paint, &stroke(line), t, None);
        pm.fill_path(&heads, &paint, FillRule::Winding, t, None);
        pm.stroke_path(&heads, &paint, &stroke(head), t, None);
    }
    pm.encode_png().ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn rotate_cursor_draws() {
        let png = super::draw_rotate_cursor(1, 2.0).expect("png");
        assert!(png.len() > 100);
        if let Ok(dir) = std::env::var("IMPRIMO_CURSOR_PNG") {
            for k in 0..8 {
                std::fs::write(format!("{dir}/rot-{k}.png"), super::draw_rotate_cursor(k, 4.0).unwrap()).unwrap();
            }
        }
    }
}
