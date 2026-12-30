# Extensions

Tools and commands of Flesh Carver that are written in TypeScript. Each folder in here is one
plugin. The app reads this folder when it starts, so a change shows after a restart, without
building anything.

A plugin has two files:

- `plugin.json` says what it is and what it offers. The app reads it without running any code.
- `main.ts` has the code. It may import other files from its own folder.

What a plugin can do to the creature is in
[`flesh-carver.ts`](../crates/flesh-plugins/sdk/flesh-carver.ts). Everything that one drag or one
run of a command does is one step to undo. The app takes care of that, also when the plugin
crashes halfway.

The three in here do the work of tools that the app has a place for already: `"drives": "Fat"` puts
the Fat tool's drags in the hands of the plugin. A plugin can also bring tools and commands of its
own. [`examples/extensions`](../examples/extensions) has a command that grows spikes and one that
exports a creature for each row of a table. To try them, set `FLESH_EXTENSIONS` to that folder:

```sh
FLESH_EXTENSIONS=examples/extensions cargo run --release -- run spikes.grow models/clawed-arm.flesh --count 5 --out spiky.flesh
```

## Brushes

A tool with `"draws": true` gets the whole way of the pointer and how hard the pen presses. Its
script decides where each dab of the brush lands, how big it is and which way it faces. What a dab
does to the clay is a formula, which the app runs over all of the clay there:

```ts
const BUMPS: Brush = {
  name: "bumps",
  formula: `
    rise = 0.1 * press * fade(away) * noise(x * 40, y * 40, z * 40)`,
};
```

The formula goes into the creature's file with the stroke. So a creature stays the same when the
brush changes, and opens without the plugin.

[`examples/extensions/tentacles`](../examples/extensions/tentacles) has two brushes. Suckers sets
two rows of cups along a limb, sized by how thick the limb is. Melt lets drips run down the skin.
Everything that they do is in one file, and it uses nothing that other plugins can't use.

A formula with `cover` paints a mask instead of moving the clay, if the stroke names one.
[`examples/extensions/grime`](../examples/extensions/grime) looks at how hollow the skin is, and
lets dirt settle into folds and creases.

The names that a formula knows are listed at `Brush` in
[`flesh-carver.ts`](../crates/flesh-plugins/sdk/flesh-carver.ts).

The API is new and will change.
