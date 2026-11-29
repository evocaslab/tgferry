//! Build script: generates the Tauri context. The commit and date stamp lives in `tgferry-core` (`version`).
fn main() {
    tauri_build::build();
}
