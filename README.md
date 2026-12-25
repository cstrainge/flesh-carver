# FleshCarver

Parametric flesh CAD: a creature modeler where the armature is the rig, the
surface is a signed distance field, and no vertices exist until export.

![A clawed arm of oxblood clay with its bone-white armature showing](docs/clawed-arm.png)

## Run it

```sh
cargo run --release -p flesh-viewport
```

Drag a joint by its marker. Drag on the flesh to scar it. Drag beside it to orbit.

`Tab` switches what dragging a joint does. The title bar and the markers show which
is on:

- **Stretch** (square markers) reshapes the body. Bones grow and shrink, and the limb
  beyond the joint comes along.
- **Move** (round markers) poses it. Pull the wrist and the elbow and shoulder turn to
  follow. Pull a fingertip and only that finger does.

Muscles follow either way. Stretch to a new elbow and the middle of the biceps comes
along partway. Close the elbow and it slides up the arm and bunches while the triceps
behind it pulls long; open it and they trade places. The more a joint folds, the more
its flesh creases instead of melting together.

![The arm at rest, with its elbow stretched down, opened, and closed with a bulging biceps](docs/muscle.png)

![Two crossed scars on an elbow, still whole with the arm opened, at rest and closed](docs/scar.png)

| Input | Does |
| --- | --- |
| `Tab` | Switch between stretching and moving |
| Ctrl-drag or Cmd-drag a square marker | Stretch to it alone, leaving the rest of the limb where it is |
| Up, Down | Bend the elbow |
| Space | Flex the elbow until you press it again |
| Ctrl+Z or Cmd+Z | Undo a scar or a pull on a joint, or with Shift, redo it |
| `[` and `]` | Narrower or wider scars |
| Alt-drag | Orbit, even on the flesh |
| Shift-drag or right-drag | Pan |
| Scroll | Zoom |
| `B` | Hide the bones, so every drag on the flesh scars it |
| `R`, `Esc` | Reset the camera, quit |

Scars and poses are not saved yet. The arm is a demo, hardcoded in
`crates/flesh-viewport/src/demo.rs`.

To open a creature, name its file. Stretching saves the file as soon as you let
go, so take a copy of the example. `--set` moves one of its sliders:

```sh
cp crates/flesh-syntax/tests/fixtures/gaunt_stalker.flesh stalker.flesh
cargo run --release -p flesh-viewport -- stalker.flesh --set starvation=1
```

Only splines are drawn so far, so the stalker is a spine. The terminal lists
what was left out.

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
  into an armature, and saves dragged points back to the file.
- `flesh-kernel`: armatures, signed distance functions and scars, with no GPU dependency.
- `flesh-viewport`: the wgpu window and its sphere-tracing shader.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT), at your option.
