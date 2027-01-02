#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use tao::{event_loop::EventLoopBuilder, window::Icon};
use windows_sys::Win32::UI::Shell::FOLDERID_RoamingAppData;

mod accounts;
mod alarm;
mod app;
mod background;
mod backup;
mod badge;
mod dialogs;
mod dock;
mod elevation;
mod flavor;
mod fonts;
mod foreground;
mod form;
mod frame;
mod instance;
mod links;
mod lock;
mod lock_state;
mod lookup;
mod memory;
mod message;
mod net;
mod pane;
mod places;
mod popups;
mod prefs;
mod region;
mod saver;
mod setup;
mod shortcuts;
mod siblings;
mod startup;
mod themes;
mod timers;
mod tray;
mod trim;
mod updater;
mod userdata;
mod vencord;
mod vencord_data;
mod weather;
mod window_state;
mod wipe;

const APP_NAME: &str = "Nebula";

/// `None` if Windows does not say where programs keep their data. Another folder would not do, as
/// the accounts, the PIN and the login have to stay.
fn data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| shortcuts::known_folder(&FOLDERID_RoamingAppData))
        .map(|dir| dir.join(APP_NAME))
}

fn window_icon() -> Option<Icon> {
    use tao::platform::windows::IconExtWindows;

    /// The icon `build.rs` embeds in the executable.
    const APP_ICON_RESOURCE: u16 = 1;
    Icon::from_resource(APP_ICON_RESOURCE, None).ok()
}

fn main() {
    let Some(data_dir) = data_dir() else {
        dialogs::show_error(
            "Nebula could not find the folder where Windows keeps the data of programs (AppData). \
             Sign out of Windows, sign in again and start Nebula once more.",
        );
        std::process::exit(1);
    };
    let Some(launch) = updater::begin(&data_dir) else {
        return;
    };
    let is_extra = match instance::claim() {
        instance::Claim::Run => false,
        instance::Claim::RunExtra => true,
        instance::Claim::Shown => return,
        instance::Claim::NoAnswer => {
            dialogs::show_error(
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
    match app::App::new(&event_loop, data_dir.clone(), window_icon(), is_extra) {
        Ok(app) => app.run(event_loop),
        Err(e) => {
            // A release build has no console, so this is the only sign that it did not start.
            updater::on_failed_start(&launch, &data_dir, &e);
            std::process::exit(1);
        }
    }
}
