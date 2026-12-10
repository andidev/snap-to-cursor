use std::path::Path;

fn main() {
    // The phone page is embedded from apps/phone/dist (`pnpm --filter @snaptocursor/phone build`).
    // Keep cargo builds/tests working when it has not been built: write a placeholder page.
    // `cargo tauri dev` does not need `beforeDevCommand` to build the phone page: the
    // phone server is plain axum, not the Tauri webview, and rust-embed reads dist from disk
    // in debug builds. Run `pnpm --filter @snaptocursor/phone build` once (or after phone
    // changes); until then dev serves the placeholder. `beforeBuildCommand` builds it for
    // `cargo tauri build`, which embeds it.
    let dist = Path::new("../../phone/dist");
    if !dist.join("index.html").exists() {
        // A release bundle must never ship the placeholder (or a stale page).
        if std::env::var("PROFILE").as_deref() == Ok("release") {
            panic!(
                "apps/phone/dist/index.html is missing, so a release build would embed a placeholder phone page. \
                 Build the phone page first: pnpm --filter @snaptocursor/phone build (cargo tauri build does this itself)."
            );
        }
        std::fs::create_dir_all(dist).expect("create phone dist dir");
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html><title>SnapToCursor</title><p>Phone page not built. Run: pnpm --filter @snaptocursor/phone build</p>",
        )
        .expect("write placeholder index.html");
    }
    println!("cargo:rerun-if-changed=../../phone/dist");
    // ScreenCaptureKit exists from macOS 12.3 and screenshots only call it on 14+ (checked at run
    // time). Weak-link it so the app still launches on older macOS without declaring a minimum.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,ScreenCaptureKit");
    }
    tauri_build::build()
}
