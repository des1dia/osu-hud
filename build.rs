fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("icon.ico").set("ProductName", "osu! HUD").set("FileDescription", "osu! HUD");
        r.compile().unwrap();
    }
    println!("cargo:rerun-if-changed=icon.ico");
}
