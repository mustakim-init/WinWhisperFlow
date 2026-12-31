#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod audio;
mod gguf;
mod gpu;
mod history;
mod hotkey;
mod inject;
mod media;
mod models;
mod overlay;
mod paths;
mod phone_mic;
mod platform;
mod services;
mod settings;
mod sfx;
mod smart;
mod stt;
mod text_cleanup;
mod tray;
mod ui;
mod update;
mod vad;
mod vocals;

use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    point, px, size, App, Bounds, KeyBinding, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions,
};

use crate::overlay::OverlayView;
use crate::ui::app::AppView;
use crate::ui::text_input::{
    Backspace, Copy, Cut, Delete, End, Home, Left, Paste, Right, SelectAll, SelectLeft,
    SelectRight,
};

fn overlay_bounds(cx: &mut App) -> Bounds<gpui::Pixels> {
    let w = px(360.);
    let h = px(72.);
    if let Some(display) = cx.primary_display() {
        let area = display.visible_bounds();
        let x = area.origin.x + (area.size.width - w) / 2.0;
        let y = area.origin.y + area.size.height - h - px(88.);
        return Bounds::new(point(x, y), size(w, h));
    }
    Bounds::new(point(px(200.), px(200.)), size(w, h))
}

fn signal_existing_instance() {
    #[cfg(target_os = "windows")]
    {
        for _ in 0..50 {
            if tray::find_window(tray::MAIN_TITLE).is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        platform::signal_existing_instance();
    }
}

fn main() {
    if !platform::acquire_single_instance() {
        signal_existing_instance();
        return;
    }
    gpui_platform::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
        // GPUI Kit: themes and the 75+ styled components (buttons, inputs,
        // menus, dialogs) used by the main window. Its Root wrapper is opened
        // below with gpui_kit::open_window so popups and menus have a host.
        gpui_kit::init(cx);
        cx.bind_keys([
            KeyBinding::new("backspace", Backspace, Some("TextInput")),
            KeyBinding::new("delete", Delete, Some("TextInput")),
            KeyBinding::new("left", Left, Some("TextInput")),
            KeyBinding::new("right", Right, Some("TextInput")),
            KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
            KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
            KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
            KeyBinding::new("home", Home, Some("TextInput")),
            KeyBinding::new("end", End, Some("TextInput")),
            KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
            KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
            KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
        ]);

        let overlay_bounds = overlay_bounds(cx);
        let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
        cx.spawn(async move |cx| {
            #[cfg(target_os = "windows")]
            let overlay = {
                let overlay_options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(overlay_bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(tray::OVERLAY_TITLE.into()),
                        ..Default::default()
                    }),
                    focus: false,
                    show: true,
                    kind: WindowKind::PopUp,
                    is_movable: false,
                    is_resizable: false,
                    is_minimizable: false,
                    window_background: WindowBackgroundAppearance::Transparent,
                    app_id: Some("WinWhisperFlow".into()),
                    ..Default::default()
                };
                let overlay = match cx
                    .open_window(overlay_options, |_window, cx| {
                        cx.new(|_| OverlayView::new())
                    })
                    .await
                {
                    Ok(handle) => handle.entity(cx).ok(),
                    Err(_) => None,
                };
                if let Some(hwnd) = tray::find_window(tray::OVERLAY_TITLE) {
                    tray::apply_overlay_styles(hwnd);
                    tray::set_overlay_visible(false);
                }
                overlay
            };
            #[cfg(not(target_os = "windows"))]
            let overlay: Option<gpui::Entity<OverlayView>> = {
                let _ = overlay_bounds;
                None
            };

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(tray::MAIN_TITLE.into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(980.), px(640.))),
                app_id: Some("WinWhisperFlow".into()),
                ..Default::default()
            };
            let opened = cx.update(|cx| {
                gpui_kit::open_window(options, cx, move |window, cx| {
                    window.on_window_should_close(cx, |_window, cx| {
                        if tray::EXIT_REQUESTED.load(Ordering::SeqCst) || !cfg!(target_os = "windows") {
                            cx.quit();
                            true
                        } else {
                            tray::hide_main_window();
                            false
                        }
                    });
                    let view = cx.new(|cx| AppView::new(cx, overlay));
                    let handle = view.downgrade();
                    cx.spawn(async move |cx| loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(50))
                            .await;
                        if handle
                            .update(cx, |view, cx| {
                                view.pump(cx);
                            })
                            .is_err()
                        {
                            break;
                        }
                    })
                    .detach();
                    view
                })
            });
            let _ = opened.await;
            #[cfg(target_os = "windows")]
            tray::apply_main_window_icon();
            if std::env::args().any(|a| a.eq_ignore_ascii_case("--minimized")) {
                tray::hide_main_window();
            }
        })
        .detach();
    });
}
