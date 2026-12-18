# Reed's Creek: The Carolina Gold Works

A first-person 3D gold-rush factory game built with [Bevy](https://bevyengine.org/) 0.20. You walk the claim as a prospector: pan the creek and the red mound by hand, build dig crews, flumes, washers and smelters, and ship the gold to the Charlotte Mint. Abigail Reed keeps the research ledger at the assay office.

The look is bright and cartoonish: animated Kenney characters, chunky low-poly trees and props, and toy-box physics where dirt clods bounce, new machines drop in and wobble, demolished ones go flying and big moments shake the camera.

![Abigail at the assay office](docs/start_02_abigail.png)
![The works from the mound](docs/late_01_mound_top.png)
![Third-person view](docs/late_04_third_person.png)
![The claim from the mound](docs/late_07_overview.png)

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

## Snap

`snap/snapcraft.yaml` packages the game as a strictly confined snap (base core24). Graphics come
from the `mesa-2404` snap through the `gpu-2404` interface; sound goes through PulseAudio/PipeWire.

```
snapcraft pack                                 # builds reeds-creek_0.3.2_amd64.snap
sudo snap install --dangerous ./reeds-creek_0.3.2_amd64.snap
sudo snap install mesa-2404                 # if snapd didn't pull it in
sudo snap connect reeds-creek:gpu-2404 mesa-2404
reeds-creek
```

Saves live in `~/snap/reeds-creek/current/.local/share/reeds-creek/`.

On Wayland the launcher links the compositor's socket into the snap's runtime directory, and
falls back to X11 (Xwayland) if it can't find it. `REEDS_CREEK_X11=1 reeds-creek` always uses X11. The game also checks the socket itself
and prints which window system it picked. Keyboard maps (xkb-data), compose tables and the
Adwaita cursors are bundled, since core24 has none of them.

## Controls

- **Walk:** WASD or arrow keys, mouse to look, Shift to run, Space to jump, H to go home to the cabin
- **View:** V switches first and third person (mouse wheel zooms in third person)
- **Mouse:** Tab or Esc frees the mouse for the build bar; click the world to look around again
- **Pan for gold:** hold the left mouse button while looking at the creek or the loose mound dirt nearby
- **Build:** 1 to 0 and - take out a building, look at the ground and click to place, R to rotate, Q to put it away
- **Mallet:** X, then click a machine to pull it down (half refund)
- **Research ledger:** E while facing Abigail, or T anywhere
- **Letters:** F folds Abigail's letter away

## Layout

- `src/sim.rs`: mountain, strata, research tree and contracts
- `src/fac.rs`: factory simulation and test bot
- `src/player.rs`: the prospector: walking, collision, first and third person camera, hands
- `src/cast.rs`: animated characters (prospector, Abigail, hired crews) with hats and tools on their bones
- `src/physics.rs`: bouncing debris, drop-in and demolish effects, camera shake
- `src/play.rs`, `src/ui.rs`, `src/view.rs`, `src/world.rs`: aiming and actions, HUD, rendering and the 3D world
- `assets/`: models (glTF), sounds, textures and fonts (DejaVu, see its license); `assets/kenney/` holds the Kenney models (CC0, see CREDITS.md)
- `tools/make_models.py`: regenerates the models in Blender (`blender -b -P tools/make_models.py`)
- `tools/make_sounds.py`: regenerates the sound effects
- `tools/import_kenney.py`: copies the Kenney models in from a kenney-assets checkout (`python3 tools/import_kenney.py /path/to/kenney-assets`)
