# Into Godot

Pick **File > Send to game engine**. The first time it asks which game: pick the `project.godot` of
your project. After that it is one click. **Send to another game** changes which one it is, and
**Send to new Godot project** makes a project with a floor and a sky, and opens it. Godot has no
installer that says where it is, so that last one asks for the program once.

Without the window:

```sh
flesh-carver export imp.flesh --send-to path/to/my-game
```

Godot imports the creature, puts it on the floor of the open scene and turns it to face you. If
something already stands there, it goes beside it. Its first move plays when the game runs. It has
worked in Godot 4.8 on Windows and Linux, with C# too, and in 4.3 on Linux.

- The first time, this adds an add-on in `addons/flesh_carver` and turns it on in
  `project.godot`. If Godot is open, restart it once.
- The creature is in `creatures/NAME`. Send it again and every copy in your scenes changes where it
  stands.
- `NAME.tscn` is yours. Put scripts, collision shapes and sounds in there. Flesh Carver writes it
  once and never again.
- `NAME.glb` and its textures are replaced each time. If you change how Godot imports one of them,
  that stays.
- The bulges of muscles and the expressions are blend shapes, and moves play them too.
- Godot makes the lighter versions for far away by itself.
- Light under the skin needs the Forward+ renderer.

## Other engines

The export dialog also writes `.glb` files, and so does `--format glb`. A `.glb` has one level of
detail, picked with `--lod`, and is in meters with y up.
