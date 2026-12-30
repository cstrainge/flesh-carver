# Images and timing without a window

To render an image without a window:

```sh
cargo run --release -- --shot arm.png --yaw 200
cargo run --release -- --shot fist.png --move fist   # one image per frame
```

The light in an image stays in front of the creature. With `--follow-light` it goes along with
the camera, as it does in the window. `--clay 464441` shows what is not painted in another clay.

To time how fast it draws, poses and sculpts on your computer, for a creature of your own or
for the sample arm:

```sh
cargo run --release -- creature.flesh --bench
```

Its last column is how far the image is behind your hand. `--knees 45` instead of a creature
times something with 45 legs, each with a muscle and a kneecap.

Two of its rows hang hair on the creature, to see what that costs. `--trial-hair 100000`
shows the same hair in an image.

If a creature is too much for the graphics card to draw 60 times a second, the window shows
it a little softer while something moves, and sharp again as soon as it stops.

On Linux the window needs `libxkbcommon-x11` (X11) or `libxkbcommon` (Wayland).
