// no console window
#![cfg_attr(windows, windows_subsystem = "windows")]

mod channel;
mod files;
mod ipc;
mod platform;
mod profile;
mod shell;
mod windows;

use std::sync::atomic::Ordering::Relaxed;

use tauri::{Manager as _, RunEvent, WindowEvent};

/// Without a console, this file is the only trace of a crash.
fn keep_crash_log() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map(ToString::to_string).unwrap_or_default();
        let text = format!(
            "ODM {} stopped at {place}: {}\n",
            env!("CARGO_PKG_VERSION"),
            info.payload_as_str().unwrap_or("")
        );
        let _ = std::fs::write(profile::data_dir().join("crash.txt"), text);
        usual(info);
    }));
}

fn main() {
    keep_crash_log();
    platform::wait_for_previous();
    let mut context = tauri::generate_context!();
    context.config_mut().identifier = channel::ID.into();
    context.config_mut().product_name = Some(channel::NAME.into());

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            // called on the main thread, which must stay free while a window is made
            let app = app.clone();
            tauri::async_runtime::spawn(async move { windows::show_main(&app) });
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("odmfile", |ctx, req, answer| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || answer.respond(files::serve(&app, &req)));
        })
        .invoke_handler(tauri::generate_handler![ipc::odm])
        .setup(|app| Ok(shell::start(app.handle())?))
        .on_window_event(|window, event| match event {
            WindowEvent::Destroyed => windows::closed(window),
            WindowEvent::ThemeChanged(_) | WindowEvent::Focused(true) => {
                shell::send_colours(window.app_handle());
            }
            _ => {}
        })
        .build(context)
        .expect("ODM could not start")
        .run(|app, event| {
            if let RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                // the last window was closed: ODM stays in the tray, or ends after pausing everything
                api.prevent_exit();
                let shell = shell::of(app);
                if !shell.quitting.load(Relaxed) && !shell.core.settings.get().minimize_to_tray {
                    shell::quit(app);
                }
            }
        });
}
