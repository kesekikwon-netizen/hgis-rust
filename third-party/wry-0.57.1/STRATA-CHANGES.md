# wry 0.57.1 as Strata builds it

This folder is wry 0.57.1 from crates.io (Apache-2.0 OR MIT, see LICENSE-APACHE and LICENSE-MIT)
with one small change in `src/webview2/mod.rs`, marked `Strata:` where it is made.

When a site starts a download in a new popup window (`window.open(..., '_blank')` or
`<form target="_blank">`, as `intranet.gis-heritage.go.kr` does for `전체다운로드`), Chromium
converts the popup's initial navigation into a download and immediately fires
`WindowCloseRequested`. Stock wry 0.57.1 calls `DestroyWindow(hwnd)` unconditionally on
`WindowCloseRequested`, which tears down the popup's WebView2 container window while the download
is still in progress and prevents `DownloadOperation::StateChanged` from firing when the file
completes (C++ Strata ignores `windowCloseRequested` during download in
`target/cpp-ref/src/app/KaHeritageBrowser.cpp:1503-1505`).

1. `src/webview2/mod.rs` (`InnerWebView`, `init_webview`, `attach_handlers`): track accepted
   in-flight downloads per view and defer `DestroyWindow(hwnd)` requested by `WindowCloseRequested`
   until the last in-flight download reaches a terminal `StateChanged` state (`COMPLETED` or
   `INTERRUPTED`), guarding `DestroyWindow(hwnd)` with a shared `hwnd_destroyed` flag so `Drop` and
   deferred callbacks never double-destroy or touch a stale `HWND`.

Remove this folder and the `[patch.crates-io]` `wry` entry in the workspace `Cargo.toml` once an
upstream `wry` release exposes a `WindowCloseRequested` handler or defers container destruction
until active downloads finish.
