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

The API is new and will change.
