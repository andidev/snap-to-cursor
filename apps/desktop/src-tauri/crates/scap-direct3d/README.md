# scap-direct3d

Screen capture on Windows.Graphics.Capture (Direct3D 11), for SnapToCursor's Windows recorder.

Vendored from [Cap](https://github.com/CapSoftware/Cap), `crates/scap-direct3d` at commit
`c3e6e5e5c7014631a153b46e49f2678a99e04fa0`. MIT License, Copyright (c) 2023 Cap Software, Inc.
(see `LICENSE-MIT`, Cap's `licenses/LICENSE-MIT`). Only `src/lib.rs` and
`src/windows_version.rs` were taken; `src/adapter_facts.rs` (unused here), `examples/` and
`tests/` (they use other Cap crates) were left out.

On other systems the crate is empty (`#![cfg(windows)]`, Windows-only dependencies).

## Patches

- `edition = "2021"` (from 2024): the `if let ... && ...` chains are written as nested `if`s.
- The app's `windows` crate version (0.101, from Cap's 0.60), so `ID3D11Texture2D` and the other
  types are the same in the crate and the app. Ported API changes:
  - `windows::core::Error::from_win32` is now `from_thread`.
  - `TimeSpan` no longer converts from `Duration`: `min_update_interval` is converted with
    `TimeSpan::from_ticks` (100 ns ticks).
  - `TypedEventHandler::new` now takes `Fn + Send + Sync`: the `FnMut` callbacks (`admit`, the
    frame callback and the closed callback) are each held in a `Mutex` and called through it.
    The public signatures are unchanged.
- Dependencies: `cap-d3d-adapter` (AGPL, not a `scap-*` crate), `workspace-hack` and `tracing`
  removed; `thiserror` kept (2.x, the version already in the app's tree).
- Device creation: `create_d3d_device_on_pinned_adapter` (which used `cap-d3d-adapter`) is
  deleted. The device is the default hardware device, then WARP on `DXGI_ERROR_UNSUPPORTED`.
- Logging: `tracing::*!` became `eprintln!` with a `scap-direct3d:` prefix; the debug-level
  ones were removed.
- `adapter_facts` (module and re-export) removed: nothing here uses it.
