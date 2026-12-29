# Into Unity

Pick **File > Send to game engine**. The first time it asks which game: pick your project's folder, or
anything inside it. After that it is one click. **Send to another game** changes which one it is.
It needs Unity 6 or newer. Make new projects in Unity Hub.

Without the window:

```sh
flesh-carver export imp.flesh --send-to path/to/MyGame
```

Unity imports the creature, puts it into the open scene and turns it to face you. If something
already stands there, it goes beside it. Its first move plays when the game runs. It has worked in
Unity 6.7 on Windows.

- The first time, this adds an editor script in `Assets/FleshCarver`. It does not go into your
  built game.
- The creature is in `Assets/Creatures/NAME`. Send it again and every copy in your scenes changes
  where it stands.
- `NAME.prefab`, the materials and the animator controller are yours. Flesh Carver makes them once.
  Later it only adds new moves to the controller.
- `NAME.fbx` and its textures are replaced each time. What you change in the import settings stays,
  and so do moves that you cut into pieces there.
- The lighter versions for far away come along as a LOD Group.
- The bulges of muscles and the expressions are blend shapes, and moves play them too.
- Flesh Carver does not save the scene for you.
- Unity's usual material has no light under the skin. The texture for it, `skin_subsurface.png`,
  comes along for a shader of your own.
