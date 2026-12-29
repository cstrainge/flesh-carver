# Send it to Unreal

Pick **File > Send to Unreal**. The first time it asks for your project's `.uproject` file, and
after that it's one click. **Send to another Unreal project** changes which one it is. **Send to new Unreal project** asks for
a name, makes a project with a floor and a sky, and opens it with the creature inside. It uses the
newest Unreal on your computer, and asks once where that is if it can't find any. Without the window:

```sh
flesh-carver export imp.flesh --send-to path/to/MyGame
```

The creature shows up in the open level, on the ground where the camera looks, with its materials on
and its first move playing. Nothing to click and nothing to set. It has worked in Unreal 5.9 on
Windows.

- The first time, this adds a small plugin to the project. Restart Unreal once after that, and again
  when it says that the plugin has changed.
- Everything is in `Content/FleshCarver/imp`. The level is not saved for you, except once in
  a project that Flesh Carver made.
- **Send it again** and the creature changes where it stands, with new and changed moves. A move
  that you deleted or renamed leaves its old clip behind.
- Notifies and curves that you add to a clip in Unreal stay. Edits to its bones or to the creature's
  own shapes are replaced the next time you send it.
- Give the materials another parent if you like, and that stays too.

To import by hand instead, there is **File > Export for Unreal** (`export --unreal`). It writes an
`.fbx` that you drop into the Content Browser with nothing to set. Color and normals are hooked up,
but an `.fbx` can't tell Unreal about roughness and light through the skin: put `skin_orm` and
`skin_subsurface` into the material yourself, or send the creature.

Either way:

- The creature is a single mesh with a material for its flesh, its bone, its eyes and its teeth,
  and with all its levels of detail.
- It stands on the floor, on a bone called `root` that you can move it by.
- Materials, textures and moves start with the creature's name.
- The clip that bends every joint is left out, and only your own moves come along.
- If the flesh jiggles, soft parts get bones of their own, with names that end in `_jiggle`.
  Your moves shift them as the flesh wobbles on the timeline. All other exports have them too.

[`tests/unreal`](../../tests/unreal/check_import.py) has a creature and a script that check an import.

An export of the whole creature goes into Unreal as well, but then turn on Flip Green Channel for
the normals.
