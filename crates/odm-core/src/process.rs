//! Starting other programs without console windows, and stopping them with their children.
use std::ffi::OsStr;

use tokio::process::{Child, Command};

pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

/// yt-dlp starts helpers (ffmpeg, deno, itself), so killing only the first process is not enough.
pub async fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let _ = command("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output()
            .await;
    }
    let _ = child.kill().await;
}

/// "sleep" or "shutdown"
pub fn power(action: &str) {
    if !cfg!(windows) {
        return;
    }
    let _ = match action {
        "shutdown" => command("shutdown").args(["/s", "/t", "0"]).spawn(),
        "sleep" => command("rundll32.exe")
            .args(["powrprof.dll,SetSuspendState", "0,1,0"])
            .spawn(),
        _ => return,
    };
}
