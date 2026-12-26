//! `vert-gui` — the desktop interface.
//!
//! The window is drawn entirely by the application: no OS title bar, no OS frame.
//! [`frame::window_frame`] paints the rounded frame and the title bar, the colours
//! live in [`theme`], and the application state in [`app::VertApp`], which shows
//! one page at a time: the translation, the history or the settings. [`mark`]
//! is the mark of the application, drawn in the window and made into its icon.

pub mod app;
pub mod frame;
pub mod history;
pub mod i18n;
pub mod mark;
pub mod paint;
pub mod theme;
pub mod widgets;

/// Opens the desktop application. Returns only when the window is closed.
pub fn run() -> eframe::Result<()> {
    app::launch(app::LaunchOptions::default())
}
