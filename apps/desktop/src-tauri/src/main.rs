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
    snaptocursor::app::run();
}
