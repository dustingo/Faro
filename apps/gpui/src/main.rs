mod actions;
mod app;
mod assets;
#[allow(dead_code)]
mod bot_fields;
#[allow(dead_code)]
mod bridge;
mod comparison;
#[allow(dead_code)]
mod i18n;
#[allow(dead_code)]
mod icons;
#[allow(dead_code)]
mod markdown;
#[allow(dead_code)]
mod models;
mod prefs;
mod pty;
#[allow(dead_code)]
mod rail_sort;
mod state;
#[allow(dead_code)]
mod studio;
mod terminal;
mod terminal_help;
#[allow(dead_code)]
mod theme;
mod tray;
mod ui;
mod views;

use gpui::{prelude::*, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, px, size};

use crate::app::{
    GlobalEscapeAction, NewBotAction, OpenPaletteAction, OpenSettingsAction, ShowInboxAction,
    TerminalEscapeAction,
};
use crate::assets::AppAssets;
use crate::bridge::Bridge;
use crate::prefs::GuiPrefs;
use crate::pty::PtyManager;
use crate::state::AppState;
use faro_core::config::RuntimePaths;
use faro_core::SchedulerController;

fn main() {
    let paths = RuntimePaths::discover(None, None);
    let prefs = GuiPrefs::load(&paths.data_dir);
    let tokio_rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("faro-bg")
        .build()
        .expect("failed to start background runtime");
    let (tx, rx) = async_channel::unbounded();
    let scheduler = SchedulerController::new();
    let pty = PtyManager::default();
    let bridge = Bridge::new(
        paths.clone(),
        scheduler,
        pty,
        tokio_rt.handle().clone(),
        tx,
    );

    gpui_platform::application()
        .with_assets(AppAssets)
        .run(move |cx: &mut gpui::App| {
            gpui_component::init(cx);
            cx.bind_keys([
                KeyBinding::new("cmd-k", OpenPaletteAction, None),
                KeyBinding::new("cmd-f", OpenPaletteAction, None),
                KeyBinding::new("ctrl-k", OpenPaletteAction, None),
                KeyBinding::new("cmd-n", NewBotAction, None),
                KeyBinding::new("cmd-i", ShowInboxAction, None),
                KeyBinding::new("cmd-,", OpenSettingsAction, None),
                KeyBinding::new("escape", GlobalEscapeAction, None),
                KeyBinding::new("escape", TerminalEscapeAction, Some("Terminal")),
            ]);
            cx.on_window_closed(|cx, _window_id| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let (tray_tx, tray_rx) = async_channel::unbounded();
            let tray_handle = tray::TrayHandle::create(tray_tx);
            let bridge_for_window = bridge.clone();
            let prefs_for_window = prefs.clone();
            let rx_for_window = rx.clone();
            let tray_for_window = tray_handle.clone();
            let tray_rx_for_window = tray_rx.clone();

            let bounds = Bounds::centered(None, size(px(1120.), px(760.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Faro".into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(840.), px(580.))),
                app_id: Some("io.faro.desktop".into()),
                ..Default::default()
            };
            cx.open_window(options, move |window, cx| {
                let view = cx.new(|cx| {
                    AppState::new(
                        window,
                        cx,
                        bridge_for_window,
                        rx_for_window,
                        prefs_for_window,
                    )
                });
                view.update(cx, |this, cx| {
                    this.tray = tray_for_window;
                    crate::tray::attach_listener(tray_rx_for_window, cx);
                    this.attach_window_observers(window, cx);
                    this.start_background();
                });
                cx.new(|cx| gpui_component::Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
