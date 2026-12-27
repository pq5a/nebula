# Nebula's changes to wry 0.47.2

This is wry 0.47.2 from crates.io, used through `[patch.crates-io]` in Nebula's `Cargo.toml`.
Left out: examples, the development dependencies only they need, and the changelog, security and
mobile documents. Licences are unchanged (`LICENSE-APACHE`, `LICENSE-MIT`).

Every changed spot is marked `NEBULA PATCH` with the number below.

1. `src/webview2/mod.rs`: `create_environment` and `create_controller` returned from their callback
   before sending anything when WebView2 reported an error. `webview2_com::wait_with_pump` does not
   notice a closed channel, so the caller waited forever. The error is now sent and returned.
2. `src/webview2/mod.rs`: when creating a web view fails, its container window (`WRY_WEBVIEW`) is
   destroyed and its controller closed. Failed attempts used to stay stacked over the other views.
3. `src/lib.rs`, `src/webview2/mod.rs`: new `PageLoadEvent::Failed`, reported instead of `Finished`
   when the site could not be reached, so Nebula can show its own page.

To move to a newer wry, check whether it still needs these, apply them again or delete this folder
and the `[patch.crates-io]` section.
