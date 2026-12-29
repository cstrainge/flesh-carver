# Known limits

What doesn't work yet, or hasn't been tried. Take a line out once it's no longer true.

## The window

- On a Mac, the graphics card of a MacBook restarted in two runs on 28 December 2026. That has been
  worked on since, but nobody has tried it on a Mac again yet. So save your work in other programs
  first. Commands such as `flesh-carver export` don't use the graphics card, so they are safe.
- The view shows the color and shine of masks and cuts, but not their pores, **Height** and **Light through**. Those are in the exported textures.
- Hair doesn't swing.

## Exports

- Hair and feathers come along as flat strips with a picture on them in `.fbx` and `.glb` files.
  `.obj` files and prints leave them out. The strips have been looked at in Blender, not yet in an
  engine.
- Sending to Unreal has worked in Unreal 5.9 on Windows, started from the command line. The entries
  in the File menu and new Unreal projects haven't been tried there yet.
- An `.fbx` can't bring roughness or light through the skin into Unreal.
  [Sending the creature](unreal.md) can.
- Jiggle and loose plates are not in the clips of an ordinary export.
- Sending to Godot has worked in Godot 4.8 on Windows, with C#, and in 4.8 and 4.3 on Linux, each
  time started from the command line. Mac, versions before 4.3 and the entries in the File menu
  haven't been tried.
- Sending to Unity has worked in Unity 6.7 on Windows, started from the command line. Play mode, Mac,
  Linux, older versions of Unity 6 and the entries in the File menu haven't been tried.
- In Unity and Unreal, standing a new creature beside what is already there hasn't been tried yet.
- Substance, slicers and resin printers haven't been tried.
- Parts inherited from another creature's file can't be cut off.
