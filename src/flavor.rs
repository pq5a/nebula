//! What differs between the public build and the dev build. Every other source file is the same.

use tao::event_loop::ControlFlow;

use crate::app::App;

/// Whether newer GitHub releases are offered to the user.
pub const CHECKS_FOR_UPDATES: bool = true;

/// Whether Nebula's web views allow the browser's developer tools.
pub const HAS_DEVTOOLS: bool = cfg!(debug_assertions);

/// Extra script injected into Discord pages, before Nebula's own.
pub fn extra_script() -> Option<String> {
    None
}

/// Receives page messages the app itself does not know.
pub fn on_message(_: &mut App, _pane: usize, _message: &str, _: &mut ControlFlow) {}
