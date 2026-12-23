/// Windows takes the program's icon and name from here. GPUI adds the declaration of modern features itself.
fn main() {
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    tauri_winres::WindowsResource::new()
        .set_icon_with_id("../assets/icon.ico", "1")
        .set("ProductName", "Omni Download Manager")
        .set("FileDescription", "Omni Download Manager")
        .compile()
        .expect("the resources are valid");
}
