# How the code is laid out

- `flesh-syntax`: reads `.flesh` files and saves edits back. `GRAMMAR.md` describes
  the format.
- `flesh-creature`: layers bases and traits, works out sliders, grows the result
  into an armature, and saves changes made by hand back to the file. It also reads and
  writes scars and poses; `src/carving.rs` describes the `carving` block.
- `flesh-kernel`: armatures, signed distance functions and scars, with no GPU dependency.
- `flesh-viewport`: what the app does, without its window: the tools, the commands and their
  shortcuts, and the sphere-tracing shader. New tools start in `src/tools.rs`, and
  `src/commands.rs` lists all that the search finds. `src/shaders/map.wgsl` explains the map
  that keeps rays from looking at every part. `src/trip.rs` describes recordings.
- `flesh-cli`: the commands for scripts and build processes.
- `flesh-carver`: the program itself, with its window and its panels, made with GPUI.
