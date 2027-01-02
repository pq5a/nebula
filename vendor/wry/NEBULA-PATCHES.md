# Nebula's changes to wry 0.47.2

This is wry 0.47.2 from crates.io, used through `[patch.crates-io]` in Nebula's `Cargo.toml`.
Left out: examples, the development dependencies only they need, and the changelog, security and
mobile documents. Licences are unchanged (`LICENSE-APACHE`, `LICENSE-MIT`).

Every changed spot is marked `NEBULA PATCH` with the number below, except the lint settings at the
end of `Cargo.toml`, which are marked `Changed by Nebula`.

1. `src/webview2/mod.rs`: `create_environment` and `create_controller` returned from their callback
   before sending anything when WebView2 reported an error. `webview2_com::wait_with_pump` does not
   notice a closed channel, so the caller waited forever. The error is now sent and returned.
2. `src/webview2/mod.rs`: when creating a web view fails, its container window (`WRY_WEBVIEW`) is
   destroyed and its controller closed. Failed attempts used to stay stacked over the other views.
3. `src/lib.rs`, `src/webview2/mod.rs`: new `PageLoadEvent::Failed`, reported instead of `Finished`
   when the site could not be reached or trusted, so Nebula can show its own page. Cancelled
   navigations, downloads and error pages the site itself sends still count as `Finished`.
4. `src/lib.rs`, `src/webview2/mod.rs`: new `WebViewExtWindows::clear_all_browsing_data_then`, which
   says when the data is gone and whether that worked. `clear_all_browsing_data` ignores both.
5. `src/webview2/mod.rs`: a message from a page whose address `http::Uri` refuses, such as `blob:` or
   one over 65,534 bytes, is ignored. It used to end the program.
6. `Cargo.toml`: some lints are allowed, as Cargo shows the warnings of a crate kept in the project.

To move to a newer wry, check whether it still needs these, apply them again or delete this folder
and the `[patch.crates-io]` section.
