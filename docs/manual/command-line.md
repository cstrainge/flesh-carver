# Use it in a build

A build process can make everything a game needs straight from the `.flesh` files. These
commands open no window, need no graphics card and ask nothing:

```sh
cargo build --release -p flesh-carver   # makes target/release/flesh-carver

flesh-carver export creatures --out-dir build                # a whole folder
flesh-carver export imp.flesh --set bulky=0.5 --out brute.fbx  # with a slider moved
flesh-carver set imp.flesh bulky=1 --turn arm.1=0,0,40 --out brute.flesh
flesh-carver info imp.flesh                                  # its sliders and joints
flesh-carver check creatures                                 # can all of it be read?
```

- `export` never changes a creature. `--texture-size 8k` is for a hero, `512` is quicker for a trial build,
  `--layers` splits bones and flesh, `--unreal` is for Unreal, and `--format obj --lod 2` gives the lightest quads.
- All variants of a creature have the same bones, turned the same way at rest, and shapes with
  the same names. Only where the bones are differs. That is made for sharing one set of
  animations between all of them, with each variant keeping its own lengths. The setting for
  that in Unreal should be **Skeleton** under Translation Retargeting.
- `set` saves the result as another creature. It only replaces a file with `--force`, and only
  changes the creature itself with `--in-place`. An export is always at rest, whatever the pose.
- What `export` already put in an `--out-dir` is skipped as long as nothing about it has
  changed: the creature, what it inherits, the options and FleshCarver itself. A hidden file
  there, `.flesh-carver.json`, keeps track. `--rebuild` makes everything again.
- They end with 0 if all went well, 1 if a creature failed and 2 if the command makes no sense.
  A bad creature does not stop the others. With `--strict`, `export` and `set` also fail when
  something in the file would be left out.
- On the same computer, the same creature and options give the same files, byte for byte.
- `info --json` is for other programs. `flesh-carver export --help` lists every option.

A crowd comes from one creature with sliders and a table, with a row for each variant and a
column for each slider. A cell that is empty leaves the slider where the creature has it:

```csv
name,bulky,hunch
grunt_01,0.3,-0.2
grunt_02,-0.6,0.8
```

```sh
flesh-carver export imp.flesh --variants crowd.csv --out-dir build
my_script | flesh-carver export imp.flesh --variants - --out-dir build
```

A script can write JSON instead: `[{"name": "grunt_01", "bulky": 0.3}, ...]`. Several are made
at once, and `--jobs` sets how many. At the end it compares
the skeletons, and says so if the variants cannot share animations.
