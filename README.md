# FleshCarver

Parametric flesh CAD: a creature modeler where the armature is the rig, the
surface is a signed distance field, and no vertices exist until export.

![A clawed arm of oxblood clay with its bone-white armature showing](docs/clawed-arm.png)

## Run it

```sh
cargo run --release -p flesh-viewport
```

To start a monster of your own, name a file that does not exist yet. You get a ball
of clay to pull limbs out of:

```sh
cargo run --release -p flesh-viewport -- monster.flesh
```

![A ball of clay, then with a neck and arms pulled out of it, then a long-armed creature with antlers and fingers](docs/growing.png)

Drag a joint by its marker. Drag on the flesh to scar it. Drag beside it to orbit.

`Tab` switches what dragging does. The title bar and the markers show which is on:

- **Stretch** (square markers) reshapes the body. Bones grow and shrink, and the limb
  beyond the joint comes along.
- **Move** (round markers) poses it. Pull the wrist and the elbow and shoulder turn to
  follow. Pull a fingertip and only that finger does.

- **Grow** (plus signs) pulls out new limbs. Drag anywhere on the body and a limb
  comes out. Press `Space` on the way to leave a joint there and keep pulling. Scroll
  or press `[` and `]` while you hold it to change the thickness. Dragging the end of
  a limb makes it longer.

Scrolling makes a joint thicker or thinner in Stretch too. `Delete` cuts off the joint
under the cursor and everything beyond it.

Muscles follow either way. Stretch to a new elbow and the middle of the biceps comes
along partway. Close the elbow and it slides up the arm and bunches while the triceps
behind it pulls long; open it and they trade places. The more a joint folds, the more
its flesh creases instead of melting together. Folded past a right angle, any joint
squeezes its flesh out in rolls on both sides of the crease.

![A plain limb bending further and further, until its flesh bulges out of the crease](docs/folding.png)

![The arm at rest, with its elbow stretched down, opened, and closed with a bulging biceps](docs/muscle.png)

![Two crossed scars on an elbow, still whole with the arm opened, at rest and closed](docs/scar.png)

| Input | Does |
| --- | --- |
| `Tab` | Switch between stretching, moving and growing |
| `Space` while growing | Leave a joint and keep pulling |
| Scroll, `[` and `]` while holding a joint | Make it thicker or thinner |
| `Delete`, `Backspace` | Cut off the joint under the cursor and all beyond it, or wipe off the scar there |
| Ctrl-drag or Cmd-drag a square marker | Stretch to it alone, leaving the rest of the limb where it is |
| Up, Down | Bend the elbow |
| Space | Flex the elbow until you press it again |
| Ctrl+Z or Cmd+Z | Undo the last change, or with Shift, redo it |
| `[` and `]` | Narrower or wider scars |
| Alt-drag | Orbit, even on the flesh |
| Shift-drag or right-drag | Pan |
| Scroll | Zoom |
| `B` | Hide the bones, so every drag on the flesh scars it |
| `R`, `Esc` | Reset the camera, quit |

There is no save button. Everything you do to a creature is on disk as soon as you let
go of the mouse, and undo takes it back there too. Its shape goes in its `.flesh` file.
Its scars and its pose go in a `.carve` file of the same name next to it, so keep the
two together. Undo goes back to how the creature was when you opened it; to get rid of
an older scar, point at it and press `Delete`.

The arm you get without a file is a demo, hardcoded in
`crates/flesh-viewport/src/demo.rs`. Nothing you do to it is saved.

To open a creature, name its file. Take a copy of the example, because working on it
changes it. `--set` moves one of its sliders:

```sh
cp crates/flesh-syntax/tests/fixtures/gaunt_stalker.flesh stalker.flesh
cargo run --release -p flesh-viewport -- stalker.flesh --set starvation=1
```

Only splines and bones are drawn so far, so the stalker is a spine. The terminal
lists what was left out. Parts inherited from another creature's file cannot be cut
off yet.

![The stalker's spine well fed, as written, and starved](docs/stalker-spine.png)

To render an image without a window:

```sh
cargo run --release -p flesh-viewport -- --shot arm.png --yaw 200
```

On Linux the window needs `libxkbcommon-x11` (X11) or `libxkbcommon` (Wayland).

## Crates

- `flesh-syntax`: reads `.flesh` files and saves edits back. `GRAMMAR.md` describes
  the format.
- `flesh-creature`: layers bases and traits, works out sliders, grows the result
  into an armature, and saves changes made by hand back to the file. It also reads and
  writes scars and poses; `src/carving.rs` describes the `.carve` format.
- `flesh-kernel`: armatures, signed distance functions and scars, with no GPU dependency.
- `flesh-viewport`: the wgpu window and its sphere-tracing shader.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT), at your option.
