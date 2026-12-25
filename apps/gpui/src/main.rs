mod actions; mod app; mod assets; mod avatars;
#[allow(dead_code)] mod bot_fields;
#[allow(dead_code)] mod bridge;
mod comparison;
#[allow(dead_code)] mod i18n;
#[allow(dead_code)] mod icons;
mod launch_agent;
#[allow(dead_code)] mod markdown;
#[allow(dead_code)] mod models;
mod prefs; mod pty;
#[allow(dead_code)] mod rail_sort;
mod state; mod terminal; mod terminal_help;
#[allow(dead_code)] mod theme;
mod tray; #[allow(dead_code)] mod ui; mod views;
#[cfg(test)] mod rearch_tests;

use faro_core::{config::RuntimePaths, SchedulerController};
use gpui::{prelude::*, px, size, Bounds, KeyBinding, Menu, MenuItem, OsAction, WindowBounds, WindowOptions};
use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};

use crate::app::{
    GlobalEscapeAction, NewBotAction, NextBotAction, OpenPaletteAction, OpenSettingsAction,
    PrevBotAction, QuitAppAction, ShowAutomationsAction, ShowInboxAction, ShowOverviewAction,
    TerminalEscapeAction, ToggleThemeAction,
};

fn main() {
    let paths = RuntimePaths::discover(None, None);
    let prefs = prefs::GuiPrefs::load(&paths.data_dir);
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_name("faro-bg").build().expect("failed to start background runtime");
    let (tx, rx) = async_channel::unbounded();
    let bridge = bridge::Bridge::new(paths, SchedulerController::new(), pty::PtyManager::default(), rt.handle().clone(), tx);

    gpui_platform::application().with_assets(assets::AppAssets).run(move |cx: &mut gpui::App| {
        gpui_component::init(cx);
        cx.on_action(|_: &QuitAppAction, cx| cx.quit());
        cx.bind_keys([
            KeyBinding::new("cmd-q", QuitAppAction, None),
            KeyBinding::new("cmd-k", OpenPaletteAction, None),
            KeyBinding::new("cmd-f", OpenPaletteAction, None),
            KeyBinding::new("ctrl-k", OpenPaletteAction, None),
            KeyBinding::new("cmd-n", NewBotAction, None),
            KeyBinding::new("cmd-2", ShowInboxAction, None),
            KeyBinding::new("cmd-3", ShowAutomationsAction, None),
            KeyBinding::new("cmd-4", ShowOverviewAction, None),
            KeyBinding::new("cmd-i", ShowInboxAction, None),
            KeyBinding::new("cmd-,", OpenSettingsAction, None),
            KeyBinding::new("alt-down", NextBotAction, None),
            KeyBinding::new("alt-up", PrevBotAction, None),
            KeyBinding::new("escape", GlobalEscapeAction, None),
            KeyBinding::new("escape", TerminalEscapeAction, Some("Terminal")),
        ]);
        cx.set_menus([
            Menu { name: "Faro".into(), disabled: false, items: vec![MenuItem::action("Settings…", OpenSettingsAction), MenuItem::separator(), MenuItem::action("Quit Faro", QuitAppAction)] },
            Menu { name: "File".into(), disabled: false, items: vec![MenuItem::action("New Bot…", NewBotAction), MenuItem::action("Command Palette…", OpenPaletteAction)] },
            Menu { name: "Edit".into(), disabled: false, items: vec![
                MenuItem::os_action("Undo", Undo, OsAction::Undo), MenuItem::os_action("Redo", Redo, OsAction::Redo), MenuItem::separator(),
                MenuItem::os_action("Cut", Cut, OsAction::Cut), MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste), MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            ]},
            Menu { name: "View".into(), disabled: false, items: vec![
                MenuItem::action("Overview", ShowOverviewAction), MenuItem::action("Inbox", ShowInboxAction),
                MenuItem::action("Automations", ShowAutomationsAction), MenuItem::separator(),
                MenuItem::action("Toggle Theme", ToggleThemeAction), MenuItem::separator(),
                MenuItem::action("Previous Bot", PrevBotAction), MenuItem::action("Next Bot", NextBotAction),
            ]},
        ]);
        cx.on_window_closed(|cx, _| if cx.windows().is_empty() { cx.quit(); }).detach();

        let (tray_tx, tray_rx) = async_channel::unbounded();
        let tray_handle = tray::TrayHandle::create(tray_tx);
        let bounds = Bounds::centered(None, size(px(1120.), px(760.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(840.), px(580.))),
            app_id: Some("io.faro.desktop".into()),
            ..gpui_component::TitleBar::window_options()
        };
        cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| state::AppState::new(window, cx, bridge.clone(), rx.clone(), prefs.clone()));
            view.update(cx, |this, cx| {
                this.tray = tray_handle;
                tray::attach_listener(tray_rx, cx);
                this.attach_window_observers(window, cx);
                this.start_background();
            });
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        }).detach_and_log_err(cx);
        cx.activate(true);
    });
}
