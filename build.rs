//! Gives the Windows program its icon.
fn main() {
    println!("cargo::rerun-if-changed=packaging/thunder-brigade.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new().set_icon("packaging/thunder-brigade.ico").compile().unwrap();
    }
}
