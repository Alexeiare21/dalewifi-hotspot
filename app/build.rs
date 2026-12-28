fn main() {
    let mut w = tauri_build::WindowsAttributes::new();
    if std::env::var_os("CARGO_FEATURE_RELEASE_APP").is_some() {
        w = w.app_manifest(include_str!("admin.manifest"));
    }
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(w)).expect("tauri-build");
}
