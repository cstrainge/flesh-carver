<p align="center">
  <img src="https://raw.githubusercontent.com/cstrainge/flesh-carver/main/docs/icon.png" width="340" alt="A ball of red clay with a cleaver sunk in the top">
</p>

<h1 align="center">Flesh Carver</h1>

<p align="center">
  <b>An expressive creature design suite, for your dreams as much as your nightmares.</b>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/cstrainge/flesh-carver/main/docs/readme/hero.png" width="700" alt="A green praying mantis, its spiked forelegs ready, turned toward you">
</p>

## Fuck triangles, they're stupid.

Flesh Carver is a free, open source app for building creatures out of bone, muscle, fat and skin.
There isn't a single polygon in it until you export. No retopology, no weight painting, and no
rig to build at the end, because the bones you started with are the rig.

When the beast is done, one export hands you the lot: a skinned mesh in clean quads, its
skeleton, its animations, texture maps, and lighter versions for when it's far away.

### It walks into Unreal by itself

Send your creature to Unreal 5.9 and it stands in your open level, on the floor, with its
materials on, moving. Hate the legs? Fix them in Flesh Carver and send it again. It changes right where
it stands. Blender gets the same creature as an `.fbx`.

### Change your mind at the worst possible moment

Making a creature is mostly remaking it. You fix the claws, step back, and see that the whole
silhouette is off. So go ahead: sculpt every last wrinkle on the neck, then decide the neck is
wrong and drag it out twice as long. The wrinkles come along. And every stroke you ever made is
still there to grab, move, change or bin.

<p align="center">
  <img src="https://raw.githubusercontent.com/cstrainge/flesh-carver/main/docs/readme/crocodile.png" width="900" alt="The same crocodile twice: as nature made it, and with a ridiculously long neck that kept every scale and fold">
</p>

### There's meat under that skin

Bend an arm and the biceps bunches up, the triceps stretches, and the flesh folds in the crook.
Draw a muscle from one bone to another and it pulls its weight. Bury ribs in a chest and they
push the skin out as it breathes. Nobody will point at the muscles. They'll just feel that the
thing is alive.

<p align="center">
  <img src="https://raw.githubusercontent.com/cstrainge/flesh-carver/main/docs/readme/arm.webp" width="600" alt="A red arm bends at the elbow, its biceps bunches up and the skin folds in the crook">
</p>

### Sculpt one leg, get eight

Do one leg properly, with its claws and its scars. `Shift`-click the other seven and they've
got all of it, each at its own size. Then mess them up one by one, because nothing alive is perfectly
symmetrical.

## Get your hands dirty

You need [Rust](https://rustup.rs). On Linux, first run
`sudo apt install libfontconfig-dev libxkbcommon-x11-dev`. On a Mac, save your work in other
programs before you start it. Then:

```sh
cargo install flesh-carver
flesh-carver
```

1. Pick **Bare torso**.
2. Pick **Grow**, hold `Ctrl` (`Cmd` on a Mac) and drag out of the body. That's a limb. Pull
   out a few more.
3. Pick **Pose** and drag one of them around.
4. Pick **Sculpt** and go nuts.

<p align="center">
  <img src="https://raw.githubusercontent.com/cstrainge/flesh-carver/main/docs/readme/window.png" width="900" alt="The Flesh Carver window: a clawed red hand, the Grow tool, and its help card open beside it">
</p>

That hand comes with the source. Grab it and rip it apart:

```sh
git clone https://github.com/cstrainge/flesh-carver
cd flesh-carver
cargo run --release models/clawed-arm.flesh
```

Now poke at everything. The bottom of the window always says what the tool in your hand does.
Hold a key and it lights up and tells you what a drag would do now. The **•••** button opens a
card with the steps and the tricks. Can't find something? Click the box at the top, or press
`Ctrl+K`, and type what you want in your own words. "Horn" works. Nothing you break is
permanent: undo goes all the way back, and no file changes until you save.

## Dig deeper

- [The help cards](https://github.com/cstrainge/flesh-carver/tree/main/crates/flesh-viewport/help), one for every tool
- [The manual](https://github.com/cstrainge/flesh-carver/blob/main/docs/manual/README.md): Unreal, Blender, keys, files and running it in a build
- [How the code is laid out](https://github.com/cstrainge/flesh-carver/blob/main/docs/crates.md)

## License

[MIT](https://github.com/cstrainge/flesh-carver/blob/main/LICENSE-MIT) or [Apache 2.0](https://github.com/cstrainge/flesh-carver/blob/main/LICENSE-APACHE), whichever you like. What you make with it
is yours.
