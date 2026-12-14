#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
fn main() {
    if std::env::args().any(|arg| arg == "--mcp") {
        if let Err(error) = t113_desk_lib::run_mcp() {
            eprintln!("DSC MCP: {error}");
            std::process::exit(1);
        }
        return;
    }
    t113_desk_lib::run();
}
