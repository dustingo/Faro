use std::sync::{Arc, Mutex};

use async_channel::Sender;

use crate::i18n::UiLanguage;

#[derive(Debug, Clone)]
pub enum TrayEvent { Show, Inbox, NewBot, RunNow, Recent(usize), Quit }

#[derive(Default)]
struct TrayShared { recent_ids: Vec<String> }

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    use objc2::rc::Retained;
    use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
        NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusBarButton, NSStatusItem,
        NSVariableStatusItemLength,
    };
    use objc2_foundation::{NSData, NSObject, NSObjectProtocol, NSSize, NSString};

    struct TargetIvars { events: Sender<TrayEvent> }

    define_class!(
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        #[ivars = TargetIvars]
        struct TrayTarget;
        unsafe impl NSObjectProtocol for TrayTarget {}
        impl TrayTarget {
            #[unsafe(method(trayActivated:))]
            fn tray_activated(&self, _sender: &NSStatusBarButton) { let _ = self.ivars().events.try_send(TrayEvent::Show); }
            #[unsafe(method(trayMenuItemInvoked:))]
            fn tray_menu_item_invoked(&self, sender: &NSMenuItem) {
                let ev = match sender.tag() {
                    1 => TrayEvent::Show, 2 => TrayEvent::Inbox, 3 => TrayEvent::Recent(0),
                    4 => TrayEvent::Recent(1), 5 => TrayEvent::Recent(2), 6 => TrayEvent::NewBot,
                    7 => TrayEvent::RunNow, 8 => TrayEvent::Quit, _ => return,
                };
                let _ = self.ivars().events.try_send(ev);
            }
        }
    );

    impl TrayTarget {
        fn new(mtm: MainThreadMarker, events: Sender<TrayEvent>) -> Retained<Self> {
            unsafe { msg_send![super(Self::alloc(mtm).set_ivars(TargetIvars { events })), init] }
        }
    }

    pub struct TrayInner {
        mtm: MainThreadMarker, status_bar: Retained<NSStatusBar>, status_item: Retained<NSStatusItem>,
        target: Retained<TrayTarget>, menu: RefCell<Option<Retained<NSMenu>>>,
        #[allow(dead_code)] image: RefCell<Option<Retained<NSImage>>>,
    }

    #[derive(Clone)]
    pub struct TrayHandle { inner: Rc<TrayInner>, shared: Arc<Mutex<TrayShared>> }

    fn make_icon() -> Option<Retained<NSImage>> {
        use image::ImageEncoder as _;
        let mut rgba = vec![0u8; 18 * 18 * 4];
        let mut set = |x: usize, y: usize| { rgba[(y * 18 + x) * 4 + 3] = 255; };
        for y in 3..16 { for x in 4..7 { set(x, y); } }
        for x in 4..15 { set(x, 3); }
        for x in 4..12 { set(x, 8); }
        for (x, y) in [(14, 14), (15, 14), (14, 15), (15, 15)] { set(x, y); }
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png).write_image(&rgba, 18, 18, image::ExtendedColorType::Rgba8).ok()?;
        let data = unsafe { NSData::dataWithBytes_length(png.as_ptr().cast(), png.len()) };
        let img = NSImage::initWithData(NSImage::alloc(), &data)?;
        img.setSize(NSSize::new(18.0, 18.0));
        img.setTemplate(true);
        Some(img)
    }

    fn add_item(menu: &NSMenu, mtm: MainThreadMarker, title: &str, tag: isize, enabled: bool, target: Option<&TrayTarget>) {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm), &NSString::from_str(title),
                target.map(|_| sel!(trayMenuItemInvoked:)), &NSString::new(),
            )
        };
        item.setTag(tag);
        item.setEnabled(enabled);
        if let Some(t) = target { unsafe { item.setTarget(Some(t.as_ref())); } }
        menu.addItem(&item);
    }

    impl TrayHandle {
        pub fn create(events: Sender<TrayEvent>) -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let status_bar = NSStatusBar::systemStatusBar();
            let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
            let (target, image) = (TrayTarget::new(mtm, events), make_icon());
            if let Some(btn) = status_item.button(mtm) {
                btn.setToolTip(Some(&NSString::from_str("Faro · Bot 工作台")));
                if let Some(img) = image.as_ref() { btn.setImage(Some(img)); }
                unsafe { btn.setTarget(Some(target.as_ref())); btn.setAction(Some(sel!(trayActivated:))); }
            }
            let h = Self {
                inner: Rc::new(TrayInner { mtm, status_bar, status_item, target, menu: RefCell::new(None), image: RefCell::new(image) }),
                shared: Arc::new(Mutex::new(TrayShared::default())),
            };
            h.update_menu("运行中 0    未读 0    异常 0", &[], &[], UiLanguage::Zh);
            Some(h)
        }

        pub fn update_menu(&self, summary: &str, recent_labels: &[String], recent_ids: &[String], lang: UiLanguage) {
            if let Ok(mut s) = self.shared.lock() { s.recent_ids = recent_ids.to_vec(); }
            let (mtm, en, t) = (self.inner.mtm, lang == UiLanguage::En, Some(&*self.inner.target));
            let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Faro"));
            add_item(&menu, mtm, summary, 0, false, None);
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            add_item(&menu, mtm, if en { "Open Inbox" } else { "打开收件箱" }, 2, true, t);
            for i in 0..3 {
                add_item(&menu, mtm, recent_labels.get(i).map_or("—", String::as_str), 3 + i as isize, recent_labels.get(i).is_some(), t);
            }
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            add_item(&menu, mtm, if en { "New Bot" } else { "新建 Bot" }, 6, true, t);
            add_item(&menu, mtm, if en { "Run current Bot" } else { "运行当前 Bot" }, 7, true, t);
            add_item(&menu, mtm, if en { "Quit Faro" } else { "退出程序" }, 8, true, t);
            *self.inner.menu.borrow_mut() = Some(menu.clone());
            self.inner.status_item.setMenu(Some(&menu));
        }

        pub fn recent_ids(&self) -> Vec<String> { self.shared.lock().map(|s| s.recent_ids.clone()).unwrap_or_default() }
    }

    impl Drop for TrayInner {
        fn drop(&mut self) { self.status_item.setMenu(None); self.status_bar.removeStatusItem(&self.status_item); }
    }

    fn each_main_window(f: impl Fn(&objc2_app_kit::NSWindow)) {
        if let Some(mtm) = MainThreadMarker::new() {
            let wins = objc2_app_kit::NSApplication::sharedApplication(mtm).windows();
            for i in 0..wins.count() {
                let w = wins.objectAtIndex(i);
                if w.canBecomeMainWindow() { f(&w); }
            }
        }
    }

    pub fn hide_windows() { each_main_window(|w| w.orderOut(None)); }
    pub fn show_windows() {
        each_main_window(|w| w.makeKeyAndOrderFront(None));
        if let Some(mtm) = MainThreadMarker::new() {
            let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
            unsafe { let _: () = msg_send![&*app, activateIgnoringOtherApps: true]; }
        }
    }
    pub fn sync_window_appearance(theme: crate::theme::ThemeKind) {
        if let Some(mtm) = MainThreadMarker::new() {
            let name = match theme { crate::theme::ThemeKind::Dark => unsafe { NSAppearanceNameDarkAqua }, crate::theme::ThemeKind::Light => unsafe { NSAppearanceNameAqua } };
            if let Some(a) = NSAppearance::appearanceNamed(name) {
                let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
                app.setAppearance(Some(&a));
                let wins = app.windows();
                for i in 0..wins.count() { wins.objectAtIndex(i).setAppearance(Some(&a)); }
            }
        }
    }
    pub fn prefers_reduced_motion() -> bool {
        use objc2::runtime::{AnyClass, AnyObject, Bool};
        unsafe {
            let Some(cls) = AnyClass::get(c"NSWorkspace") else { return false };
            let ws: *mut AnyObject = msg_send![cls, sharedWorkspace];
            if ws.is_null() { return false; }
            let v: Bool = msg_send![ws, accessibilityDisplayShouldReduceMotion];
            v.as_bool()
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::*;
    #[derive(Clone)]
    pub struct TrayHandle;
    impl TrayHandle {
        pub fn create(_: Sender<TrayEvent>) -> Option<Self> { None }
        pub fn update_menu(&self, _: &str, _: &[String], _: &[String], _: UiLanguage) {}
        pub fn recent_ids(&self) -> Vec<String> { Vec::new() }
    }
    pub fn hide_windows() {}
    pub fn show_windows() {}
    pub fn sync_window_appearance(_: crate::theme::ThemeKind) {}
    pub fn prefers_reduced_motion() -> bool { false }
}

pub use platform::{hide_windows, prefers_reduced_motion, show_windows, sync_window_appearance, TrayHandle};

pub fn update_menu(h: &TrayHandle, summary: &str, labels: &[String], ids: &[String], lang: UiLanguage) {
    h.update_menu(summary, labels, ids, lang);
}

pub fn attach_listener(rx: async_channel::Receiver<TrayEvent>, cx: &mut gpui::Context<crate::state::AppState>) {
    cx.spawn(async move |this, cx| {
        while let Ok(ev) = rx.recv().await {
            let _ = this.update(cx, |this, cx| { this.handle_tray_event(ev, cx); cx.notify(); });
        }
    }).detach();
}

impl crate::state::AppState {
    pub fn handle_tray_event(&mut self, ev: TrayEvent, cx: &mut gpui::Context<Self>) {
        match ev {
            TrayEvent::Show => { show_windows(); self.pending_focus_root = true; }
            TrayEvent::Inbox => { show_windows(); self.pending_focus_root = true; self.navigate(crate::models::CenterMode::Inbox, cx); }
            TrayEvent::NewBot => { show_windows(); self.pending_focus_root = true; self.open_create_bot_modal_request(cx); }
            TrayEvent::RunNow => if let Some(id) = self.active_bot().map(|b| b.id.clone()).or_else(|| self.bots.first().map(|b| b.id.clone())) { self.run_bot(&id, cx); },
            TrayEvent::Recent(i) => if let Some(id) = self.tray.as_ref().and_then(|t| t.recent_ids().get(i).cloned()) {
                show_windows(); self.pending_focus_root = true; self.show_bot(&id, None, cx);
            },
            TrayEvent::Quit => { self.bridge.pty.close_all(); self.bridge.scheduler.power.shutdown(); self.save_prefs(); cx.quit(); }
        }
    }
}
