use std::path::Path;

fn main() {
    // The phone page is embedded from apps/phone/dist (`pnpm --filter @snaptocursor/phone build`).
    // Keep cargo builds/tests working when it has not been built: write a placeholder page.
    let dist = Path::new("../../phone/dist");
    if !dist.join("index.html").exists() {
        std::fs::create_dir_all(dist).expect("create phone dist dir");
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html><title>SnapToCursor</title><p>Phone page not built. Run: pnpm --filter @snaptocursor/phone build</p>",
        )
        .expect("write placeholder index.html");
    }
    println!("cargo:rerun-if-changed=../../phone/dist");
    tauri_build::build()
}
