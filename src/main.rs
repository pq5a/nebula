#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use tao::{event_loop::EventLoopBuilder, window::Icon};

mod accounts;
mod app;
mod background;
mod backup;
mod badge;
mod dialogs;
mod dock;
mod flavor;
mod fonts;
mod foreground;
#[cfg(target_os = "windows")]
mod frame;
mod instance;
mod links;
mod lock;
mod lookup;
mod memory;
mod message;
mod pane;
mod places;
mod prefs;
mod setup;
mod siblings;
mod startup;
mod themes;
mod tray;
mod updater;
mod userdata;
mod vencord;
mod vencord_data;
mod weather;
mod window_state;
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

fn main() {
    let is_extra = match instance::claim() {
        instance::Claim::Run => false,
        instance::Claim::RunExtra => true,
        instance::Claim::Shown => return,
        instance::Claim::NoAnswer => {
            updater::show_error(
                "Nebula is already open, but it is not answering. Wait a moment and try again. \
                 If that does not help, end Nebula in Task Manager and start it again.",
            );
            return;
        }
    };
    let event_loop = EventLoopBuilder::<app::AppEvent>::with_user_event().build();
    if !is_extra {
        instance::listen(event_loop.create_proxy());
    }
    match app::App::new(&event_loop, data_dir(), window_icon(), is_extra) {
        Ok(app) => app.run(event_loop),
        Err(e) => {
            // A release build has no console, so this is the only sign that it did not start.
            updater::show_error(&e);
            std::process::exit(1);
        }
    }
}
