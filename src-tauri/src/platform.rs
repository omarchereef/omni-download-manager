//! What only Windows can do. On other systems (used for development) most of it does nothing.
use std::path::Path;

pub fn read_clipboard() -> String {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .unwrap_or_default()
}

pub fn write_clipboard(text: String) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|e| e.to_string())
}

/// Decodes the picture itself, for what the system has no thumbnail of.
fn decode(path: &Path, size: u32) -> Option<image::DynamicImage> {
    if std::fs::metadata(path).ok()?.len() > 60 * 1024 * 1024 {
        return None;
    }
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    Some(if img.width() > size {
        img.thumbnail(size, size * 4)
    } else {
        img
    })
}

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use std::{
        os::windows::{ffi::OsStrExt, process::CommandExt},
        path::{Path, PathBuf},
        sync::{LazyLock, OnceLock, mpsc},
    };

    use tauri_winrt_notification::{IconCrop, Toast};
    use windows::{
        Win32::{
            Foundation::{CloseHandle, HWND, SIZE},
            Graphics::Dwm::DwmExtendFrameIntoClientArea,
            Graphics::Gdi::{
                BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS,
                DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, GetPixel, HBITMAP, ReleaseDC,
            },
            System::{
                Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
                Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState},
                Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
            },
            UI::Controls::MARGINS,
            UI::{
                Shell::{
                    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY,
                },
                WindowsAndMessaging::FindWindowW,
            },
        },
        core::PCWSTR,
    };
    use winreg::{
        RegKey, enums::HKEY_CURRENT_USER, enums::HKEY_LOCAL_MACHINE, enums::KEY_SET_VALUE,
    };

    use crate::channel::{ID, NAME, SHORT};

    fn user_key(path: &str) -> Option<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(path).ok()
    }

    pub fn is_win11() -> bool {
        static YES: LazyLock<bool> = LazyLock::new(|| {
            RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
                .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
                .is_ok_and(|b| b.parse::<u32>().is_ok_and(|b| b >= 22000))
        });
        *YES
    }

    /// After an update or a crash the previous ODM can take a moment to disappear. The single-instance plugin would
    /// see it, try to hand over to it, and end: ODM would not open. `-sim` and `-siw` are the plugin's names.
    pub fn wait_for_previous() {
        let wide = |s: String| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (mutex, window) = (wide(format!("{ID}-sim")), wide(format!("{ID}-siw")));
        for _ in 0..100 {
            // SAFETY: both names end with 0 and outlive the calls; the handle is closed right away
            let dying = unsafe {
                OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(mutex.as_ptr()))
                    .map(|h| CloseHandle(h))
                    .is_ok()
                    && FindWindowW(None, PCWSTR(window.as_ptr())).is_err()
            };
            if !dying {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    pub fn system_is_dark() -> bool {
        user_key(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme").ok())
            == Some(0)
    }

    /// Windows draws its backdrop only where the frame reaches: everywhere, or just past the top edge.
    pub fn extend_frame(window: *mut std::ffi::c_void, only_top: bool) {
        let side = if only_top { 0 } else { -1 };
        let margins = MARGINS {
            cxLeftWidth: side,
            cxRightWidth: side,
            cyTopHeight: if only_top { 1 } else { -1 },
            cyBottomHeight: side,
        };
        // SAFETY: `margins` outlives the call; a wrong window only gives an error
        let _ = unsafe { DwmExtendFrameIntoClientArea(HWND(window), &margins) };
    }

    pub fn screen_colour(x: i32, y: i32) -> Option<[u8; 3]> {
        // SAFETY: the DC of the screen is released after its only use
        let colour = unsafe {
            let dc = GetDC(None);
            let c = GetPixel(dc, x, y);
            ReleaseDC(None, dc);
            c.0
        };
        let [r, g, b, outside] = colour.to_le_bytes();
        (outside == 0).then_some([r, g, b])
    }

    /// rrggbbaa
    pub fn accent() -> String {
        user_key(r"Software\Microsoft\Windows\DWM")
            .and_then(|k| k.get_value::<u32, _>("AccentColor").ok())
            .map(|c| {
                let [r, g, b, _] = c.to_le_bytes();
                format!("{r:02x}{g:02x}{b:02x}ff")
            })
            .unwrap_or_default()
    }

    pub fn start_with_windows(on: bool) -> Result<(), String> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
            .map_err(|e| e.to_string())?;
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let command = format!("\"{}\" --hidden", exe.display());
            key.set_value(SHORT, &command).map_err(|e| e.to_string())
        } else {
            let _ = key.delete_value(SHORT);
            Ok(())
        }
    }

    /// ODM 1.x registered itself under another name: the entry becomes ours.
    pub fn take_over_autostart() {
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_SET_VALUE,
        ) && key.delete_value("electron.app.ODM").is_ok()
        {
            let _ = start_with_windows(true);
        }
    }

    // ---------- notifications ----------
    static ICON: OnceLock<PathBuf> = OnceLock::new();

    /// Windows shows this name and picture above every notification of ODM.
    pub fn prepare_notifications(data: &Path) {
        let icon = data.join("icon.png");
        let _ = std::fs::write(&icon, include_bytes!("../../assets/icon.png"));
        if let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(format!(r"Software\Classes\AppUserModelId\{ID}"))
        {
            let _ = k.set_value("DisplayName", &NAME);
            let _ = k.set_value("IconUri", &icon.display().to_string());
        }
        let _ = ICON.set(icon);
    }

    pub fn notify(title: &str, body: &str, clicked: impl Fn() + Send + 'static) {
        let mut t = Toast::new(ID)
            .title(title)
            .text1(body)
            .on_activated(move |_| {
                clicked();
                Ok(())
            });
        if let Some(icon) = ICON.get() {
            t = t.icon(icon, IconCrop::Square, "ODM");
        }
        if let Err(e) = t.show() {
            eprintln!("notification: {e}");
        }
    }

    // ---------- power ----------
    /// Windows forgets the request when its thread ends, so one thread lives as long as the app.
    pub fn keep_awake(on: bool) {
        static THREAD: LazyLock<mpsc::Sender<bool>> = LazyLock::new(|| {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                for on in rx {
                    let state = if on {
                        ES_CONTINUOUS | ES_SYSTEM_REQUIRED
                    } else {
                        ES_CONTINUOUS
                    };
                    // SAFETY: takes no pointers
                    unsafe { SetThreadExecutionState(state) };
                }
            });
            tx
        });
        let _ = THREAD.send(on);
    }

    // ---------- pictures ----------
    /// The same picture that File Explorer shows, also for videos and documents.
    pub fn thumbnail(path: &Path, size: u32) -> Option<image::DynamicImage> {
        // SAFETY: COM is started and ended on this same thread, after every COM object is gone
        let picture = unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let picture = shell_thumbnail(path, size);
            if com.is_ok() {
                CoUninitialize();
            }
            picture
        };
        picture.or_else(|| super::decode(path, size))
    }

    unsafe fn shell_thumbnail(path: &Path, size: u32) -> Option<image::DynamicImage> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let n = size as i32;
        // SAFETY: `wide` ends with 0 and outlives the call; the bitmap is ours to delete
        unsafe {
            let item: IShellItemImageFactory =
                SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
            let bitmap = item
                .GetImage(SIZE { cx: n, cy: n }, SIIGBF_THUMBNAILONLY)
                .ok()?;
            let picture = pixels(bitmap);
            let _ = DeleteObject(bitmap.into());
            picture
        }
    }

    unsafe fn pixels(bitmap: HBITMAP) -> Option<image::DynamicImage> {
        let mut info = BITMAP::default();
        // SAFETY: the sizes given are those of the buffers; the DC is deleted
        unsafe {
            let len = size_of::<BITMAP>() as i32;
            if GetObjectW(bitmap.into(), len, Some((&raw mut info).cast())) == 0 {
                return None;
            }
            let (w, h) = (info.bmWidth, info.bmHeight);
            let mut data = vec![0u8; usize::try_from(w * h * 4).ok()?];
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top line first
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(None);
            let lines = GetDIBits(
                dc,
                bitmap,
                0,
                h as u32,
                Some(data.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(dc);
            if lines == 0 {
                return None;
            }
            let see_through = data.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
            for p in data.as_chunks_mut::<4>().0 {
                p.swap(0, 2); // BGRA → RGBA
                if see_through {
                    // colours are already multiplied by alpha: put them on white
                    let white = 255 - p[3];
                    p[..3].iter_mut().for_each(|c| *c = c.saturating_add(white));
                }
                p[3] = 255;
            }
            image::RgbaImage::from_raw(w as u32, h as u32, data).map(Into::into)
        }
    }

    pub fn run_installer(file: &Path) -> Result<(), String> {
        std::process::Command::new(file)
            .arg("/S")
            .creation_flags(0x0000_0008) // DETACHED_PROCESS
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("The installer could not be started: {e}"))
    }
}

#[cfg(not(windows))]
pub use other::*;

#[cfg(not(windows))]
mod other {
    use std::path::Path;

    pub fn is_win11() -> bool {
        false
    }
    pub fn system_is_dark() -> bool {
        false
    }
    pub fn accent() -> String {
        String::new()
    }
    pub fn start_with_windows(_: bool) -> Result<(), String> {
        Ok(())
    }
    pub fn prepare_notifications(_: &Path) {}
    pub fn notify(title: &str, body: &str, _: impl Fn() + Send + 'static) {
        println!("[{title}] {body}");
    }
    pub fn keep_awake(_: bool) {}
    pub fn thumbnail(path: &Path, size: u32) -> Option<image::DynamicImage> {
        super::decode(path, size)
    }
    pub fn run_installer(_: &Path) -> Result<(), String> {
        Err("Automatic install works on Windows only".into())
    }

    pub fn take_over_autostart() {}
    pub fn wait_for_previous() {}
    pub fn screen_colour(_: i32, _: i32) -> Option<[u8; 3]> {
        None
    }
}
