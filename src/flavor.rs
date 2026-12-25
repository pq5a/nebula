//! What differs between the public build and the dev build.

/// Extra script injected into Discord pages.
pub const EXTRA_SCRIPT: Option<&str> = None;

/// Whether newer GitHub releases are offered to the user.
pub const CHECKS_FOR_UPDATES: bool = true;
