# Changes to the engine

These crates are from 3comp (https://github.com/teton-dev/3comp) at commit
f390d9cec4a55d816e01669ef03fdc7e9b962222, itself based on Zakuro. Both are MIT, see LICENSE. The
crates keep 3comp's version number, which saved states check. Changed here:

(`smt4/engine` is another copy of these crates, from Masakado. Nothing uses it since version 0.7.1, so changes here do
not have to go there.)

- zakuro-gpu, `raster/sprites.rs`: reports the small draws that made the pictures on the screens,
  so a scene can be recognised. `Gpu::watch_sprites` and `Gpu::shown_sprites`. It takes pictures drawn
  240 or 480 wide, as Echoes' maps are the latter.
- zakuro-gpu, `Gpu::hide_sprites`: leaves out small draws a kit names and draws the bottom screen on transparency,
  through 3comp's bottom layer. The display transfer keeps that transparency for 16-bit buffers too, and
  `Panel::clear` shows it. Vulkan only.
- zakuro-gpu, `raster/hardware.rs`: a picture copied into a wider buffer (`strided_texture_copy`) and a tiled picture
  halved into its own memory (`halve_in_place`) stay on the GPU. Shin Megami Tensei IV does both for its glow in every
  3D frame, and each made the CPU wait for the GPU. Vulkan only.
- zakuro-core, `orbit.rs` and `Config::orbit`: turns and tilts the camera of Shin Megami Tensei IV with the right
  stick, from Masakado (MIT). It hooks three of the game's functions through zakuro-aot.
- zakuro-gpu, `raster/hardware.rs`, `draw`: a draw over the whole picture replaces what was there in a taller
  buffer too. Without it, Echoes' maps showed stripes of an earlier picture. Vulkan only, not `gles.rs`.
- zakuro-core, `enhancements.txt`: a "No glow" patch for Fates.
- zakuro-core, `services/dsp_voices.rs`: logs the length of each sound under `zakuro_core::sounds`.
- zakuro-gpu, `Panel`: rounded corners and a soft shadow, in the Vulkan presenter only.
- zakuro-gpu: the Vulkan application name.
- zakuro-core, `System::hush_sounds`: keeps chosen sounds unheard, for the taps the app makes itself.
- The `rust-version` lines are gone from the manifests.
- zakuro-fs, `compressed.rs` and the `Bytes` trait: reads Azahar's compressed .zcci, .zcxi and .zcia
  files as they are, from Masakado's copy of the crate (MIT). Only the 256 KiB frames a read touches
  are decompressed. Everything that took the whole file as a slice now reads through `Bytes`.
- zakuro-aot: a new crate, from Masakado (MIT). It translates the game's code straight to ARM64 or
  x86-64 machine code while the game loads, with no compiler. `Image::new_places` is ours: it leaves
  out hints that point into functions already found. Its tests follow our version of recomp-abi.
- zakuro-core, `Config::translate`: loads the game with that crate, mods' code included, and keeps
  what the interpreter had to run in a `.hints` file, which the next start translates too.
- zakuro-cpu: Masakado's rounding, flush-to-zero and NaN rules in `vfp.rs`, and its STREX, so that
  the interpreter and the translated code agree.
- zakuro-core, `Config::patches` and `enhancements::known`: enhancements that come from a kit rather than from
  `enhancements.txt`, over the engine's own of the same name.
- zakuro-gpu, `Gpu::leave_out_bottom`: reports the bottom screen's draws without painting them, while nothing of that
  screen is shown.
