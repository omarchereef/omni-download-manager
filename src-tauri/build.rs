use std::{fs, path::Path};

/// The windows are the same web pages as before: renderer/ and the logo.
fn main() {
    let ui = Path::new("ui");
    let _ = fs::remove_dir_all(ui);
    copy(Path::new("../renderer"), &ui.join("renderer"));
    fs::create_dir_all(ui.join("assets")).unwrap();
    for icon in ["icon.png", "icon-small.png"] {
        fs::copy(
            Path::new("../assets").join(icon),
            ui.join("assets").join(icon),
        )
        .unwrap();
    }
    println!("cargo:rerun-if-changed=../renderer");
    println!("cargo:rerun-if-changed=../assets");
    println!("cargo:rerun-if-changed=src/bridge.js");
    tauri_build::build();
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        fs::copy(e.path(), to.join(e.file_name())).unwrap();
    }
}
