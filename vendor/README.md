# Libraries with a change of ours

## wgpu-hal 30.0.2
From https://crates.io/crates/wgpu-hal/30.0.2, part of https://github.com/gfx-rs/wgpu, under the MIT license or the
Apache License 2.0 (both beside it). `Cargo.toml` in the main folder puts this copy in the place of the original.

To see which graphics cards there are, the library opens the driver of every one of them. A driver that crashes then
takes the program with it, even when another card would have been picked. So `ONLY_ADAPTER` in `src/dx12/mod.rs` names the
one card that may be opened, and `enumerate_adapters` in `src/dx12/instance.rs` leaves the others alone. How the launcher
finds out which card it can use is in `crates/app/src/graphics.rs`.

The examples and what only they need are left out. For a newer version, copy it here and make the same change. The words
"Reshelve Launcher" mark every place.
