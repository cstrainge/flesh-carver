# FleshCarver

Parametric flesh CAD: a creature modeler where the armature is the rig, the
surface is a signed distance field, and no vertices exist until export.

![A clawed arm of oxblood clay with its bone-white armature showing](docs/clawed-arm.png)

## Run it

```sh
cargo run --release -p flesh-viewport
```

Drag to orbit, shift-drag or right-drag to pan, scroll to zoom. `B` toggles the
bones, `R` resets the camera, `Esc` quits. The armature is hardcoded in
`crates/flesh-viewport/src/demo.rs` for now.

To render an image without a window:

```sh
cargo run --release -p flesh-viewport -- --shot arm.png --yaw 200
```

On Linux the window needs `libxkbcommon-x11` (X11) or `libxkbcommon` (Wayland).

## Crates

- `flesh-kernel`: armatures and signed distance functions, with no GPU dependency.
- `flesh-viewport`: the wgpu window and its sphere-tracing shader.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT), at your option.
