//! What all windows of ODM have in common: their colours, their frame and Windows' tinted background.
use std::{
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
};

use gpui_kit::{
    App, Bounds, Context, Pixels, Size, TitlebarOptions, Window, WindowBackgroundAppearance,
    WindowBounds, WindowOptions,
};
use odm_core::SettingsStore;

use crate::{native, platform, theme::Theme, ui};

/// Some PCs and settings have no Mica. Found out once, when the first window is in front.
static MISSING: AtomicBool = AtomicBool::new(false);

pub fn mica() -> bool {
    platform::is_win11() && !MISSING.load(Relaxed)
}

/// Takes over the theme and accent colour of ODM's options and Windows.
pub fn apply(settings: &SettingsStore, window: &Window, cx: &mut App) -> Theme {
    let dark = match settings.get().theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => platform::system_is_dark(),
    };
    let theme = Theme::new(dark, &platform::accent());
    native::set_dark(window, dark);
    ui::theme_of_inputs(&theme, cx);
    theme
}

/// Once Windows has drawn the window in front of the others, it shows whether there is Mica.
pub fn check_mica<V: 'static>(dark: bool, window: &mut Window, cx: &mut Context<V>) {
    if !platform::is_win11() {
        return;
    }
    if !mica() {
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        return;
    }
    cx.spawn_in(window, async move |this, cx| {
        cx.background_executor()
            .timer(Duration::from_millis(400))
            .await;
        let _ = this.update_in(cx, |_, window, cx| {
            if window.is_window_active() && !native::has_mica(window, dark) {
                MISSING.store(true, Relaxed);
                window.set_background_appearance(WindowBackgroundAppearance::Opaque);
                cx.notify();
            }
        });
    })
    .detach();
}

pub fn options(
    title: &str,
    size: Size<Pixels>,
    least: Option<Size<Pixels>>,
    cx: &App,
) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        window_min_size: least,
        is_resizable: least.is_some(),
        titlebar: Some(TitlebarOptions {
            title: Some(title.to_string().into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_background: if mica() {
            WindowBackgroundAppearance::MicaBackdrop
        } else {
            WindowBackgroundAppearance::Opaque
        },
        // progress in a window that is not in front is as smooth as in front
        inactive_frame_interval: None,
        ..WindowOptions::default()
    }
}
