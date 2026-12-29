# Sliders of its own

Every creature can have its own panel of sliders on the right, such as *Bulky* or *Long
claws*, that reshape it in ways that make sense for that creature.

To make one, press *+ New slider*, reshape the creature with any tool, type a name and press
*Done*. The way it looks then is the slider all the way up. Its other end does the opposite.
*Cancel* puts everything back. A title groups several sliders together. The *...* next to a
slider gives it another shape or name, or deletes it. *Reset* puts them all to 0, and *Surprise me*
puts them somewhere at random.

Sliders can be mixed, and you can go on reshaping the creature wherever they stand. They are saved in its
file, and moving one changes a single line there. With Mirror on, a slider works on both
sides. A slider cannot add or remove parts or joints. What you sculpt, scar or paint while
you make one comes and goes with it: wrinkles for *Old*, scabs for *Sick*. At the other end a
lump becomes a dent, but scars and paint just stay away. What you sculpt at any other time
stays, wherever the sliders are.

Numbers that a file defines for its formulas show up in the same place. To try the example,
take a copy, so that saving does not change the original:

```sh
cp crates/flesh-syntax/tests/fixtures/gaunt_stalker.flesh stalker.flesh
cargo run --release -- stalker.flesh
```

Only splines and bones are drawn so far, so the stalker is a spine. The top
bar says what was left out. Parts inherited from another creature's file cannot be cut
off yet.

![The stalker's spine well fed, as written, and starved](../stalker-spine.png)
