// Prevents an extra console window on Windows release builds; harmless on macOS.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Stdio-only MCP clients launch the binary with `--mcp-stdio`. That mode runs
    // on a plain tokio runtime and never starts Tauri or the single-instance
    // plugin, which would otherwise just focus the running app.
    if std::env::args().skip(1).any(|a| a == "--mcp-stdio") {
        if let Err(e) = snaptocursor::stdio_shim::run_from_env() {
            eprintln!("snaptocursor --mcp-stdio: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    // First, before any thread or WebKitGTK exists: an AppImage re-execs with the system's GStreamer.
    #[cfg(target_os = "linux")]
    snaptocursor::recording::linux_gst::use_system_gstreamer();
    // Before WebKitGTK starts and before any other thread exists, as `set_var` needs.
    #[cfg(target_os = "linux")]
    if snaptocursor::platform::linux_rules::disable_dmabuf_renderer(
        std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").as_deref(),
        std::env::var_os("GDK_BACKEND").as_deref(),
        std::env::var_os("WAYLAND_DISPLAY").as_deref(),
    ) {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    snaptocursor::app::run();
}
