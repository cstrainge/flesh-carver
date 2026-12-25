# FleshCarver

Parametric flesh CAD: a creature modeler where the armature is the rig, the
surface is a signed distance field, and no vertices exist until export.

![A clawed arm of oxblood clay with its bone-white armature showing](docs/clawed-arm.png)

## Run it

```sh
cargo run --release -p flesh-viewport
```

Drag a joint's ring to move it, and the limb beyond it comes along. Drag on the
flesh to scar it. Drag beside it to orbit.

![Two crossed scars on an elbow, still whole with the arm opened, at rest and closed](docs/scar.png)

| Input | Does |
| --- | --- |
| Ctrl-drag or Cmd-drag a joint | Move it alone, leaving the rest of the limb where it is |
| Up, Down | Bend the elbow |
| Space | Flex the elbow until you press it again |
| Ctrl+Z or Cmd+Z | Undo a scar or a move, or with Shift, redo it |
| `[` and `]` | Narrower or wider scars |
| Alt-drag | Orbit, even on the flesh |
| Shift-drag or right-drag | Pan |
| Scroll | Zoom |
| `B` | Hide the bones, so every drag on the flesh scars it |
| `R`, `Esc` | Reset the camera, quit |

Scars are not saved yet. The arm is a demo, hardcoded in
`crates/flesh-viewport/src/demo.rs`.

To open a creature, name its file. Moving a joint saves the file as soon as you let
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
