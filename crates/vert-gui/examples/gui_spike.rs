//! Opens the main window with the development hooks, for the scripts in
//! `tools/` that measure and photograph it:
//!
//! ```text
//! VERT_GUI_SCREENSHOT=shot.png VERT_GUI_EXIT_AFTER_MS=4000 \
//!   cargo run --release -p vert-gui --example gui_spike --features dev
//! ```

fn main() -> eframe::Result<()> {
    vert_gui::app::launch(vert_gui::app::LaunchOptions::default())
}
