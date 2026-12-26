#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use tao::{event_loop::EventLoopBuilder, window::Icon};

mod accounts;
mod app;
mod background;
mod backup;
mod dialogs;
mod dock;
mod flavor;
mod foreground;
mod links;
mod lookup;
mod message;
mod pane;
mod places;
mod prefs;
mod setup;
mod themes;
mod updater;
mod userdata;
mod vencord;
mod vencord_data;
mod weather;
mod wipe;

const APP_NAME: &str = "Nebula";

fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_NAME)
}

#[cfg(target_os = "windows")]
fn window_icon() -> Option<Icon> {
    use tao::platform::windows::IconExtWindows;

    /// The icon `build.rs` embeds in the executable.
    const APP_ICON_RESOURCE: u16 = 1;
    Icon::from_resource(APP_ICON_RESOURCE, None).ok()
}

#[cfg(not(target_os = "windows"))]
fn window_icon() -> Option<Icon> {
    None
}

fn main() -> wry::Result<()> {
    let event_loop = EventLoopBuilder::<app::AppEvent>::with_user_event().build();
    let app = app::App::new(&event_loop, data_dir(), window_icon())?;
    app.run(event_loop)
}
