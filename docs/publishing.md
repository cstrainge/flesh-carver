# Publishing on crates.io

This is for whoever owns the packages there. All eight are needed for
`cargo install flesh-carver`, because it is made of the other seven.

crates.io takes five new names at once and then one every ten minutes. So the first time goes in
four steps, from a clean checkout of `main`:

```sh
cargo publish --workspace --exclude flesh-viewport --exclude flesh-cli --exclude flesh-carver
# ten minutes later
cargo publish -p flesh-viewport
# ten minutes later
cargo publish -p flesh-cli
# ten minutes later
cargo publish -p flesh-carver
```

If one of them stops halfway, cargo lists what is still missing. Publish only those, with a `-p`
for each. `--workspace` stops at the first one that is there already.

After the first time, one command does all of it. Raise the version before, in both places in
[`Cargo.toml`](../Cargo.toml): `workspace.package` and `workspace.dependencies`.

```sh
cargo publish --workspace
```

`cargo publish --workspace --dry-run` packs and builds everything the same way and sends nothing.

## What stays

- A version can never be changed or used again. A fix needs a new version.
- `cargo yank` hides a version from new projects, but everybody can still download it.
- The owner can delete a whole package on its settings page within 72 hours, or later while it has
  under 1,000 downloads a month. That only works while no other package needs it, so start with
  `flesh-carver`. Copies that others took by then stay around.
- The page shows the README as it was when that version was published. Its pictures come from the
  newest `main`, so don't move or delete one that a published README shows.
- crates.io looks for relative paths in the README in `crates/flesh-carver`, not at the top of the
  repository. So the README needs whole `https://` addresses for pictures and links. 0.0.0 did
  not have them, which is why there are copies in `crates/flesh-carver/docs`.

## Files in the packages

A package only has what is in its own folder. A file that `include_str!` or a build script reads
has to be in that crate, or the package does not build.
