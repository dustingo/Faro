use std::sync::{Arc, Mutex};

use async_channel::Sender;
use serde_json::Value;

use crate::i18n::UiLanguage;

#[derive(Debug, Clone)]
pub enum TrayEvent {
    Show,
    Inbox,
    NewBot,
    RunNow,
    Recent(usize),
    Quit,
}

#[derive(Default)]
struct TrayShared {
    recent_ids: Vec<String>,
}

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
    use objc2_foundation::{NSData, NSSize, NSObject, NSObjectProtocol, NSString};

    struct TargetIvars {
        events: Sender<TrayEvent>,
    }

    define_class!(
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        #[ivars = TargetIvars]
        struct TrayTarget;

        unsafe impl NSObjectProtocol for TrayTarget {}

        impl TrayTarget {
            #[unsafe(method(trayActivated:))]
            fn tray_activated(&self, _sender: &NSStatusBarButton) {
                let _ = self.ivars().events.try_send(TrayEvent::Show);
            }

            #[unsafe(method(trayMenuItemInvoked:))]
            fn tray_menu_item_invoked(&self, sender: &NSMenuItem) {
                let tag = sender.tag();
                let ev = match tag {
                    1 => TrayEvent::Show,
                    2 => TrayEvent::Inbox,
                    3 => TrayEvent::Recent(0),
                    4 => TrayEvent::Recent(1),
                    5 => TrayEvent::Recent(2),
                    6 => TrayEvent::NewBot,
                    7 => TrayEvent::RunNow,
                    8 => TrayEvent::Quit,
                    _ => return,
                };
                let _ = self.ivars().events.try_send(ev);
            }
        }
    );

    impl TrayTarget {
        fn new(mtm: MainThreadMarker, events: Sender<TrayEvent>) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(TargetIvars { events });
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct TrayInner {
        mtm: MainThreadMarker,
        status_bar: Retained<NSStatusBar>,
        status_item: Retained<NSStatusItem>,
        target: Retained<TrayTarget>,
        menu: RefCell<Option<Retained<NSMenu>>>,
        #[allow(dead_code)]
        image: RefCell<Option<Retained<NSImage>>>,
    }

    #[derive(Clone)]
    pub struct TrayHandle {
        inner: Rc<TrayInner>,
        shared: Arc<Mutex<TrayShared>>,
    }

    fn template_icon_rgba() -> Vec<u8> {
        const SIZE: usize = 18;
        let mut rgba = vec![0u8; SIZE * SIZE * 4];
        let set = |rgba: &mut [u8], x: usize, y: usize| {
            let offset = (y * SIZE + x) * 4;
            rgba[offset] = 0;
            rgba[offset + 1] = 0;
            rgba[offset + 2] = 0;
            rgba[offset + 3] = 255;
        };
        for y in 3..16 {
            for x in 4..7 {
                set(&mut rgba, x, y);
            }
        }
        for x in 4..15 {
            set(&mut rgba, x, 3);
        }
        for x in 4..12 {
            set(&mut rgba, x, 8);
        }
        set(&mut rgba, 14, 14);
        set(&mut rgba, 15, 14);
        set(&mut rgba, 14, 15);
        set(&mut rgba, 15, 15);
        rgba
    }

    fn make_icon() -> Option<Retained<NSImage>> {
        use image::ImageEncoder as _;
        let rgba = template_icon_rgba();
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&rgba, 18, 18, image::ExtendedColorType::Rgba8)
            .ok()?;
        let data = unsafe { NSData::dataWithBytes_length(png.as_ptr().cast(), png.len()) };
        let image = NSImage::initWithData(NSImage::alloc(), &data)?;
        image.setSize(NSSize::new(18.0, 18.0));
        image.setTemplate(true);
        Some(image)
    }

    fn add_item(
        menu: &NSMenu,
        mtm: MainThreadMarker,
        title: &str,
        tag: isize,
        enabled: bool,
        target: &TrayTarget,
    ) {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(sel!(trayMenuItemInvoked:)),
                &NSString::new(),
            )
        };
        item.setTag(tag);
        item.setEnabled(enabled);
        unsafe { item.setTarget(Some(target.as_ref())) };
        menu.addItem(&item);
    }

    fn add_disabled(menu: &NSMenu, mtm: MainThreadMarker, title: &str) {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                None,
                &NSString::new(),
            )
        };
        item.setEnabled(false);
        menu.addItem(&item);
    }

    impl TrayHandle {
        pub fn create(events: Sender<TrayEvent>) -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let status_bar = NSStatusBar::systemStatusBar();
            let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
            let target = TrayTarget::new(mtm, events);
            let image = make_icon();
            if let Some(button) = status_item.button(mtm) {
                button.setToolTip(Some(&NSString::from_str("Faro · Bot 工作台")));
                if let Some(img) = image.as_ref() {
                    button.setImage(Some(img));
                }
                unsafe {
                    button.setTarget(Some(target.as_ref()));
                    button.setAction(Some(sel!(trayActivated:)));
                }
            }
            let handle = TrayHandle {
                inner: Rc::new(TrayInner {
                    mtm,
                    status_bar,
                    status_item,
                    target,
                    menu: RefCell::new(None),
                    image: RefCell::new(image),
                }),
                shared: Arc::new(Mutex::new(TrayShared::default())),
            };
            handle.update_menu("运行中 0    未读 0    异常 0", &[], &[], UiLanguage::Zh);
            Some(handle)
        }

        pub fn update_menu(
            &self,
            summary: &str,
            recent_labels: &[String],
            recent_ids: &[String],
            lang: UiLanguage,
        ) {
            if let Ok(mut shared) = self.inner_shared().lock() {
                shared.recent_ids = recent_ids.to_vec();
            }
            let mtm = self.inner.mtm;
            let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Faro"));
            add_disabled(&menu, mtm, summary);
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            add_item(&menu, mtm, if lang == UiLanguage::En { "Open Inbox" } else { "打开收件箱" }, 2, true, &self.inner.target);
            for i in 0..3 {
                let label = recent_labels.get(i).cloned().unwrap_or_else(|| "—".to_string());
                add_item(&menu, mtm, &label, 3 + i as isize, recent_labels.get(i).is_some(), &self.inner.target);
            }
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            add_item(&menu, mtm, if lang == UiLanguage::En { "New Bot" } else { "新建 Bot" }, 6, true, &self.inner.target);
            add_item(&menu, mtm, if lang == UiLanguage::En { "Run current Bot" } else { "运行当前 Bot" }, 7, true, &self.inner.target);
            add_item(&menu, mtm, if lang == UiLanguage::En { "Quit Faro" } else { "退出程序" }, 8, true, &self.inner.target);
            *self.inner.menu.borrow_mut() = Some(menu.clone());
            self.inner.status_item.setMenu(Some(&menu));
        }

        pub fn recent_ids(&self) -> Vec<String> {
            self.inner_shared()
                .lock()
                .map(|s| s.recent_ids.clone())
                .unwrap_or_default()
        }

        fn inner_shared(&self) -> &Arc<Mutex<TrayShared>> {
            &self.shared
        }
    }

    impl Drop for TrayInner {
        fn drop(&mut self) {
            self.status_item.setMenu(None);
            self.status_bar.removeStatusItem(&self.status_item);
        }
    }

    pub fn hide_windows() {
        if let Some(mtm) = MainThreadMarker::new() {
            let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
            let windows = app.windows();
            for i in 0..windows.count() {
                let win = windows.objectAtIndex(i);
                win.orderOut(None);
            }
        }
    }

    pub fn show_windows() {
        if let Some(mtm) = MainThreadMarker::new() {
            let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
            let windows = app.windows();
            for i in 0..windows.count() {
                let win = windows.objectAtIndex(i);
                win.makeKeyAndOrderFront(None);
            }
            unsafe {
                let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
            }
        }
    }

    pub fn sync_window_appearance(theme: crate::theme::ThemeKind) {
        if let Some(mtm) = MainThreadMarker::new() {
            let name = match theme {
                crate::theme::ThemeKind::Dark => unsafe { NSAppearanceNameDarkAqua },
                crate::theme::ThemeKind::Light => unsafe { NSAppearanceNameAqua },
            };
            if let Some(appearance) = NSAppearance::appearanceNamed(name) {
                let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
                app.setAppearance(Some(&appearance));
                let windows = app.windows();
                for i in 0..windows.count() {
                    let win = windows.objectAtIndex(i);
                    win.setAppearance(Some(&appearance));
                }
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::*;

    #[derive(Clone)]
    pub struct TrayHandle;

    impl TrayHandle {
        pub fn create(_events: Sender<TrayEvent>) -> Option<Self> {
            None
        }
        pub fn update_menu(&self, _summary: &str, _recent_labels: &[String], _recent_ids: &[String], _lang: UiLanguage) {}
        pub fn recent_ids(&self) -> Vec<String> {
            Vec::new()
        }
    }

    pub fn hide_windows() {}
    pub fn show_windows() {}
    pub fn sync_window_appearance(_theme: crate::theme::ThemeKind) {}
}

pub use platform::TrayHandle;

pub fn update_menu(
    handle: &TrayHandle,
    summary: &str,
    recent_labels: &[String],
    recent_ids: &[String],
    lang: UiLanguage,
) {
    handle.update_menu(summary, recent_labels, recent_ids, lang);
}

pub fn hide_windows() {
    platform::hide_windows();
}

pub fn show_windows() {
    platform::show_windows();
}

pub fn sync_window_appearance(theme: crate::theme::ThemeKind) {
    platform::sync_window_appearance(theme);
}

pub fn attach_listener(
    tray_rx: async_channel::Receiver<TrayEvent>,
    cx: &mut gpui::Context<crate::state::AppState>,
) {
    
    cx.spawn(async move |this, cx| {
        while let Ok(ev) = tray_rx.recv().await {
            let _ = this.update(cx, |this, cx| {
                this.handle_tray_event(ev, cx);
                cx.notify();
            });
        }
    })
    .detach();
}

impl crate::state::AppState {
    pub fn handle_tray_event(&mut self, ev: TrayEvent, cx: &mut gpui::Context<Self>) {
        match ev {
            TrayEvent::Show => {
                show_windows();
                self.window_visible = true;
                self.pending_focus_root = true;
                self.studio.last_frame = None;
                self.sync_studio(cx);
            }
            TrayEvent::Inbox => {
                show_windows();
                self.window_visible = true;
                self.pending_focus_root = true;
                self.navigate(crate::models::CenterMode::Inbox, cx);
            }
            TrayEvent::NewBot => {
                show_windows();
                self.window_visible = true;
                self.pending_focus_root = true;
                self.open_create_bot_modal_request(cx);
            }
            TrayEvent::RunNow => {
                if let Some(bot) = self.active_bot() {
                    self.run_bot(&bot.id, cx);
                } else if let Some(bots) = self.bots.first().cloned() {
                    self.run_bot(&bots.id, cx);
                }
            }
            TrayEvent::Recent(idx) => {
                if let Some(tray) = self.tray.clone() {
                    if let Some(id) = tray.recent_ids().get(idx).cloned() {
                        show_windows();
                        self.window_visible = true;
                        self.pending_focus_root = true;
                        self.show_bot(&id, None, cx);
                    }
                }
            }
            TrayEvent::Quit => {
                self.bridge.pty.close_all();
                self.bridge.scheduler.power.shutdown();
                self.save_prefs();
                cx.quit();
            }
        }
    }
}

#[allow(dead_code)]
fn _unused_json(_v: Value) {}
