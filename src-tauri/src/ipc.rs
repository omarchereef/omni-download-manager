//! Everything the windows can ask for. The names are the ones the pages have always used.
use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
};

use odm_core::{NewDownload, category_library, detect_browsers, from_js, install_extension};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, LogicalSize, Manager as _, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::{
    channel::{BETA, REPO, SUPPORT_URL},
    files, platform,
    shell::{self, Shell},
    windows,
};

struct Args(std::vec::IntoIter<Value>);

impl Args {
    fn next<T: DeserializeOwned>(&mut self) -> Result<T, String> {
        from_js(self.0.next().unwrap_or(Value::Null))
    }
    fn text(&mut self) -> String {
        self.next().unwrap_or_default()
    }
}

fn to<T: serde::Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

fn paired(shell: &Shell) -> Value {
    let s = shell.core.settings.get();
    let list = s.paired_browsers.iter();
    list.map(|p| json!({ "browser": p.browser, "added": p.added }))
        .collect()
}

fn look(app: &AppHandle) -> Value {
    json!({ "dark": shell::is_dark(app), "accent": platform::accent(), "win11": platform::is_win11() })
}

fn with(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

/// Programs are never started by a click on a web address, so only web addresses are opened.
fn open_web(app: &AppHandle, url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Not a web address".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

fn open_path(app: &AppHandle, path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("The file is not there any more".into());
    }
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn odm(
    window: WebviewWindow,
    channel: String,
    args: Vec<Value>,
) -> Result<Value, String> {
    let app = window.app_handle().clone();
    let shell = shell::of(&app);
    let core = &shell.core;
    let m = &core.manager;
    let mut a = Args(args.into_iter());
    let done = Ok(Value::Null);
    match channel.as_str() {
        // ---------- the main window ----------
        "state" => Ok(with(
            json!({ "items": m.list(), "settings": *core.settings.get(), "queueRunning": m.is_queue_running(),
                "tools": core.tools.status(), "version": core.config.version, "beta": BETA,
                "port": shell.port.load(Relaxed), "platform": std::env::consts::OS, "repo": REPO,
                "supportUrl": SUPPORT_URL, "update": shell.updater.state() }),
            look(&app),
        )),
        "describe" => {
            let d = NewDownload {
                url: a.text(),
                ..NewDownload::default()
            };
            to(core.describe(d, true).await)
        }
        "probe-media" => to(core.probe_media(&a.text()).await?),
        "add" => {
            let d: NewDownload = a.next()?;
            let now = d.start != Some(false) && !d.queue;
            let id = m.add(d)?;
            if now && core.settings.get().show_progress_window {
                windows::show_progress(&app, &id);
            }
            to(id)
        }
        "start" => {
            a.next::<Vec<String>>()?.iter().for_each(|id| m.start(id));
            done
        }
        "pause" => {
            a.next::<Vec<String>>()?.iter().for_each(|id| m.pause(id));
            done
        }
        "pause-all" => {
            m.pause_all();
            done
        }
        "remove" => {
            let ids: Vec<String> = a.next()?;
            let with_files = a.next().unwrap_or(false);
            ids.iter().for_each(|id| windows::close_progress(&app, id));
            Ok(json!({ "errors": m.remove(&ids, with_files).await }))
        }
        "remove-completed" => {
            m.remove_completed().await;
            done
        }
        "start-queue" => {
            m.start_queue();
            done
        }
        "stop-queue" => {
            m.stop_queue();
            done
        }
        "set-queued" => {
            let ids: Vec<String> = a.next()?;
            m.set_queued(&ids, a.next()?);
            done
        }
        "redownload" => {
            m.redownload(&a.text());
            done
        }
        "rename" => {
            let id = a.text();
            m.rename(&id, &a.text()).map(|()| Value::Null)
        }
        "show-progress" => {
            windows::show_progress(&app, &a.text());
            done
        }
        "open-main" => {
            windows::show_main(&app);
            done
        }

        // ---------- files ----------
        "open-file" => open_path(&app, Path::new(&a.text())).map(|()| Value::Null),
        "show-in-folder" => {
            let path = PathBuf::from(a.text());
            if path.exists() {
                app.opener()
                    .reveal_item_in_dir(&path)
                    .map_err(|e| e.to_string())?;
            } else {
                open_path(&app, path.parent().unwrap_or(Path::new("")))?;
            }
            done
        }
        "open-path" => {
            let path = PathBuf::from(a.text());
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            open_path(&app, &path).map(|()| Value::Null)
        }
        "choose-folder" => {
            let mut dialog = app.dialog().file().set_parent(&window);
            let mut from = PathBuf::from(a.text());
            // a category's folder may not exist yet
            while !from.as_os_str().is_empty() && !from.is_dir() {
                from.pop();
            }
            if !from.as_os_str().is_empty() {
                dialog = dialog.set_directory(from);
            }
            let (tx, rx) = tokio::sync::oneshot::channel();
            dialog.pick_folder(move |f| {
                let _ = tx.send(f);
            });
            let path = rx.await.ok().flatten().and_then(|f| f.into_path().ok());
            to(path)
        }
        "thumb" => to(files::thumbnail(&app, &a.text()).await),
        "image-size" => {
            let path = PathBuf::from(a.text());
            let size = m
                .owns(&path)
                .then(|| image::image_dimensions(&path).ok())
                .flatten();
            to(size.map(|(w, h)| json!({ "width": w, "height": h })))
        }
        "open-external" => open_web(&app, &a.text()).map(|()| Value::Null),
        "copy" => platform::write_clipboard(a.text()).map(|()| Value::Null),
        "read-clipboard" => to(platform::read_clipboard()),

        // ---------- options ----------
        "save-settings" => {
            let before = core.settings.get().clone();
            let now = core.settings.patch(a.next()?)?;
            m.apply_settings().await;
            if now.theme != before.theme {
                shell::apply_theme(&app);
            }
            if now.start_with_windows != before.start_with_windows {
                platform::start_with_windows(now.start_with_windows)?;
            }
            to(now)
        }
        "categories-library" => Ok(category_library()),
        "tools-install" => {
            let which = a.text();
            let push = || {
                let _ = app.emit("tools", core.tools.status());
            };
            core.tools.install(&which, push).await?;
            Ok(core.tools.status())
        }
        "browsers" => to(detect_browsers()),
        "browser-install" => {
            let r = install_extension(&a.text(), &shell.resources, &shell.data)?;
            platform::write_clipboard(r.target.display().to_string())?;
            open_path(&app, &r.folder)?;
            to(r)
        }
        "paired" => Ok(paired(&shell)),
        "unpair-all" => {
            core.pairing.clear();
            Ok(paired(&shell))
        }
        "update-check" => to(shell.updater.check().await),
        "update-state" => to(shell.updater.state()),
        "update-install" => {
            let file = shell.updater.download().await?;
            // silent: it closes ODM, replaces the files and starts the new version
            if let Err(e) = platform::run_installer(&file) {
                shell.updater.failed(&e);
                return Err(e);
            }
            shell::quit(&app);
            done
        }

        // ---------- small windows ----------
        "info-get" => {
            let asked = shell.asked.lock().expect("no panics while locked");
            let info = json!({ "info": asked.get(&a.text()), "settings": *core.settings.get() });
            Ok(with(info, look(&app)))
        }
        "info-submit" => {
            let token = a.text();
            let o: Value = a.next()?;
            let Some(asked) = shell
                .asked
                .lock()
                .expect("no panics while locked")
                .remove(&token)
            else {
                return done;
            };
            let text = |k: &str| o[k].as_str().unwrap_or("").to_string();
            let (dir, category) = (text("dir"), text("category"));
            if o["rememberDir"] == true {
                core.settings.change(|s| {
                    if let Some(c) = s.categories.iter_mut().find(|c| c.id == category) {
                        c.folder.clone_from(&dir);
                    }
                })?;
            }
            let later = o["later"] == true;
            let id = m.add(NewDownload {
                file_name: text("fileName"),
                dir,
                category,
                description: match text("description") {
                    d if d.is_empty() => asked.request.description.clone(),
                    d => d,
                },
                queue: later,
                start: Some(!later),
                ..asked.request
            })?;
            let _ = window.close();
            if !later && core.settings.get().show_progress_window {
                windows::show_progress(&app, &id);
            }
            to(id)
        }
        "progress-get" => Ok(with(json!({ "item": m.get(&a.text()) }), look(&app))),
        "pair-get" => Ok(with(json!({ "who": core.pairing.pending() }), look(&app))),
        "pair-answer" => {
            let id = a.text();
            core.pairing.answer(&id, a.next().unwrap_or(false));
            let _ = window.close();
            done
        }

        // ---------- title bar ----------
        "win-size" => {
            let size = LogicalSize::new(a.next::<f64>()?, a.next::<f64>()?);
            windows::resize(&window, size);
            done
        }
        "win-backdrop" => to(windows::has_backdrop(&window)),
        "win-min" => {
            let _ = window.minimize();
            done
        }
        "win-max" => {
            windows::toggle_maximized(&window);
            done
        }
        "win-close" => {
            let _ = window.close();
            done
        }
        "win-drag" => {
            let _ = window.start_dragging();
            done
        }
        _ => Err(format!("Unknown request {channel}")),
    }
}
