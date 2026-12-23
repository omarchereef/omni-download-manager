//! The parts of Windows that neither the window library nor `platform` covers.
#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use std::sync::Arc;

    use gpui_kit::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use tray_icon::{
        MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
        menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    };
    use windows::{
        Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, POINT},
            Graphics::{
                Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
                Gdi::ClientToScreen,
            },
            System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
            UI::WindowsAndMessaging::{
                GWL_STYLE, GetClientRect, GetWindowLongPtrW, SW_RESTORE, SWP_FRAMECHANGED,
                SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow,
                SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_CAPTION,
            },
        },
        core::{BOOL, HSTRING},
    };

    use crate::{
        channel::{ID, NAME},
        platform,
        shell::{Command, Sender},
    };

    /// False when ODM already runs: that one shows its window, and this one has to end.
    pub fn first_instance(tell: Sender) -> bool {
        let name = HSTRING::from(format!("{ID}-show"));
        // SAFETY: `name` outlives the call. The handle stays open until the program ends.
        let (event, exists) = unsafe {
            match CreateEventW(None, false, false, &name) {
                Ok(e) => (e, GetLastError() == ERROR_ALREADY_EXISTS),
                Err(_) => return true,
            }
        };
        if exists {
            // SAFETY: the handle is valid
            let _ = unsafe { SetEvent(event) };
            return false;
        }
        let event = event.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: nobody closes the handle
            while unsafe { WaitForSingleObject(HANDLE(event as _), INFINITE) }.0 == 0 {
                let _ = tell.send_blocking(Command::Show);
            }
        });
        true
    }

    fn hwnd(window: &Window) -> Option<HWND> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as _)),
            _ => None,
        }
    }

    /// The window's frame and Mica follow the theme chosen in ODM, not only the one of Windows.
    pub fn set_dark(window: &Window, dark: bool) {
        let (Some(h), on) = (hwnd(window), BOOL::from(dark)) else {
            return;
        };
        // SAFETY: `on` outlives the call and its size is given
        let _ = unsafe {
            DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const on).cast(), 4)
        };
    }

    /// Which way of asking for Mica a test wants to see.
    pub fn test_look() -> Option<String> {
        std::env::var("ODM_TEST_LOOK").ok()
    }

    /// Windows draws Mica only behind windows that have a title bar of its own kind, and only where the frame
    /// reaches. GPUI hides that title bar, but leaves its style out as well.
    pub fn prepare_mica(window: &Window) {
        let look = test_look().unwrap_or_default();
        let (Some(h), true) = (hwnd(window), look != "plain") else {
            return;
        };
        if look != "frame" {
            let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            // SAFETY: takes no pointers
            unsafe {
                let style = GetWindowLongPtrW(h, GWL_STYLE);
                SetWindowLongPtrW(h, GWL_STYLE, style | WS_CAPTION.0 as isize);
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, flags);
            }
        }
        if look != "caption" {
            platform::extend_frame(h.0, look == "top");
        }
    }

    pub fn bring_to_front(window: &Window) {
        if let Some(h) = hwnd(window) {
            // SAFETY: takes no pointers
            unsafe {
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
            }
        }
    }

    /// False when Windows draws no Mica behind the window (some PCs and settings do not).
    pub fn has_mica(window: &Window, dark: bool) -> bool {
        let Some(h) = hwnd(window) else { return true };
        let (mut at, mut size) = (POINT::default(), Default::default());
        // SAFETY: both outlive the calls
        unsafe {
            if GetClientRect(h, &mut size).is_err() {
                return true;
            }
            at.x = size.right / 3;
            at.y = 3; // above the search box
            let _ = ClientToScreen(h, &mut at);
        }
        platform::screen_colour(at.x, at.y).is_none_or(|rgb| {
            // without Mica a light window is quite white there, and a dark one nearly black
            if dark {
                rgb.iter().any(|c| *c > 20) && rgb.iter().all(|c| *c < 200)
            } else {
                rgb.iter().any(|c| *c < 252)
            }
        })
    }

    pub fn tray(tell: Sender) -> Option<TrayIcon> {
        let menu = Menu::new();
        let line = |id: &str, text: &str| MenuItem::with_id(id, text, true, None);
        menu.append_items(&[
            &line("open", "Open ODM"),
            &PredefinedMenuItem::separator(),
            &line("queue", "Start queue"),
            &line("pause", "Pause all"),
            &PredefinedMenuItem::separator(),
            &line("exit", "Exit"),
        ])
        .ok()?;
        let to = tell.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let _ = to.try_send(match e.id.0.as_str() {
                "queue" => Command::StartQueue,
                "pause" => Command::PauseAll,
                "exit" => Command::Quit,
                _ => Command::Show,
            });
        })));
        TrayIconEvent::set_event_handler(Some(move |e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                let _ = tell.try_send(Command::Show);
            }
        }));
        let img = image::load_from_memory(include_bytes!("../../assets/tray.png"))
            .ok()?
            .into_rgba8();
        let (w, h) = img.dimensions();
        TrayIconBuilder::new()
            .with_icon(tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()?)
            .with_tooltip(NAME)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .ok()
    }
}

#[cfg(not(windows))]
pub use other::*;

#[cfg(not(windows))]
mod other {
    use gpui_kit::Window;

    use crate::shell::Sender;

    pub struct TrayIcon;
    impl TrayIcon {
        pub fn set_tooltip(&self, _: Option<String>) -> Result<(), ()> {
            Ok(())
        }
    }
    pub fn first_instance(_: Sender) -> bool {
        true
    }
    pub fn set_dark(_: &Window, _: bool) {}
    pub fn bring_to_front(window: &Window) {
        window.activate_window();
    }
    pub fn test_look() -> Option<String> {
        None
    }
    pub fn prepare_mica(_: &Window) {}
    pub fn has_mica(_: &Window, _: bool) -> bool {
        false
    }
    pub fn tray(_: Sender) -> Option<TrayIcon> {
        None
    }
}
