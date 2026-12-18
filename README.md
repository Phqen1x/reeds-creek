# Reed's Creek: The Carolina Gold Works

A 3D factory game built with [Bevy](https://bevyengine.org/) 0.20. Dig a finite mountain, belt the dirt through crushers and washers, smelt the gold and ship it to the Charlotte Mint.

![Early build](docs/start_02_build.png)
![Late game](docs/late_01_overview.png)

## Build and run

Needs Rust 1.100 or newer.

```sh
cargo run --release
```

On Linux you also need the usual Bevy system packages (ALSA and udev headers, Vulkan driver).

### Command-line flags

- `--fresh`: start a new game instead of loading the save
- `--no-save`: don't write a save file
- `--shots DIR`: render screenshots to DIR and exit (`--warp MIN` jumps ahead MIN minutes)
- `--bot SECS --speed N`: let the test bot play for SECS seconds at N times speed

## Controls

- **Move camera:** WASD or arrow keys, Shift to go faster, Q/E to rotate, middle or right mouse to drag
- **Build:** 1 to 0 and - pick a building, left click to place, R to rotate, right click or Esc to cancel
- **Demolish:** X
- **Research:** T

## Layout

- `src/sim.rs`: mountain, strata, research tree and contracts
- `src/fac.rs`: factory simulation and test bot
- `src/play.rs`, `src/ui.rs`, `src/view.rs`, `src/world.rs`: input, HUD, rendering and the 3D world
- `assets/`: models (glTF), sounds, textures and fonts (DejaVu, see its license)
- `tools/make_models.py`: regenerates the models in Blender (`blender -b -P tools/make_models.py`)
- `tools/make_sounds.py`: regenerates the sound effects
