# The `.flesh` grammar

The specification shows the format through two examples in section 7 and has no
formal grammar. This is the grammar the parser accepts, followed by each place
where the specification leaves room for more than one reading.

The golden rule is artist simplicity: the artist just wants to make a wicked
monster. Where a file has one obvious meaning, the parser accepts it. It reports
an error only where guessing could quietly build the wrong creature.

## Grammar

`NL` marks the end of a line. Quoted words are keywords only in the positions
shown, and are ordinary names everywhere else.

```
file        = (creature | trait | scatter)*

creature    = "creature" NAME (":" NAME ("+" NAME)*)? "{" section* "}"
trait       = "trait" NAME "{" section* "}"
section     = "params"    "{" param* "}"
            | "materials" "{" (NAME block)* "}"
            | "anatomy"   "{" (NAME NAME block | scatter)* "}"
            | "react"     "{" (path op expr NL)* "}"
            | "sliders"   "{" (NAME "{" (path op expr NL)* "}")* "}"
            | "size"      "{" property* "}"
param       = NAME "=" expr ("[" range "]")? ("rand" "(" range ")")? NL   (either order)
block       = "{" property* "}"
property    = NAME op expr NL

scatter     = "scatter" NAME "on" path "{" (property | curve | override)* "}"
curve       = "params" "(" "t" ")" block
override    = "override" "at" "t" "=" expr args? block

range       = expr ".." expr
op          = "=" | "+=" | "-=" | "*=" | "/="
expr        = expr ("+" | "-" | "*" | "/") expr | "-" expr | path
            | NUMBER | COLOR | STRING | "true" | "false"
            | "(" expr ")" | "(" expr "," (expr ("," expr)*)? ","? ")"
            | "[" (expr ("," expr)* ","?)? "]"
path        = NAME ("." NAME | "[" expr "]" | args)*
args        = "(" (arg ("," arg)* ","?)? ")"
arg         = (NAME ":")? expr

NAME        = a letter or _, then letters, digits and _
NUMBER      = (digits ("." digits?)? | "." digits) (("e" | "E") ("+" | "-")? digits)? UNIT?
UNIT        = "deg" | "mm" | "cm" | "m" | "in" | "ft"
COLOR       = "#" and six or three hex digits
STRING      = '"' and any characters except '"' and a line break '"'
COMMENT     = "//" to the end of the line
```

A file can also have a `carving { ... }` block outside of everything else, with one thing to
a line: the pose, the masks and the sculpting. It is not part of this grammar, because it can
be very long. `flesh-creature` takes it out before the rest is parsed, and
`src/carving.rs` there describes it. A new kind of property or part goes in the grammar here.
Something that is done to a creature stroke by stroke, or that is only about its pose, goes
in that block.

`*` and `/` bind tighter than `+` and `-`, operators of equal strength group to
the left, and a leading `-` binds tighter than all four. An `expr` or `path` can
nest at most 128 deep.

## Ambiguities

### Text

1. **Comments.** The specification promises that comments survive edits but
   never shows one. Comments run from `//` to the end of the line. `#` would
   clash with colors: `#facade` is both a word and a color. There are no block
   comments.
2. **Line breaks.** The specification claims to avoid "indentation fragility"
   but does not say what ends a statement. A line break does, except inside
   `(...)` or `[...]` and straight after a binary operator. Indentation never
   matters. Two statements on one line are an error.
3. **`0..1`.** Two dots are always a range, so this runs from 0 to 1. `.5` and
   `1.` are numbers.
4. **Units.** Only `deg` appears. Any other suffix, such as `rad` or `cm`, is an
   error. The tree keeps `42deg` as 42 with a degrees flag and converts nothing.
5. **Colors.** Only six-digit colors appear. `#FA3` also works, as short for
   `#FFAA33`. Eight digits are an error, because nothing says what alpha means.
6. **Strings.** Only `layer("...")` uses them. There are no escapes, so a
   backslash is an ordinary character.
7. **Names.** Letters from any language work, so `Chloë` can name a creature.

### Structure

8. **Prototype or trait.** `base_biped + trait_emaciated` gives both the same
   syntax, and only the prefixes tell them apart. The tree keeps one ordered
   list, and name resolution finds out which is which. See
   [Inheritance](#inheritance) for how they combine.
9. **Declaring a trait.** No example shows one. The parser reads
   `trait name { ... }`, with the same sections as a creature and no bases of
   its own.
10. **Finding a base.** There is no import syntax. Bases are plain names, and
    the parser does not look for them.
11. **Where a scatter lives.** The prose lists scatters under `anatomy`, but the
    example stands alone. Both are accepted. A standalone scatter does not say
    which creature its `cranium.jaw_arc` belongs to.
12. **"Five semantic sections".** Inheritance is written in the header, which
    leaves four blocks. They may appear in any order, be left out or repeat. A
    file may hold several creatures.
13. **Primitive types.** Only five of the types described in section 3 appear in
    the example, so the spelling of the others is unknown. Any name is accepted
    as a type, and a later stage must reject the bad ones.
14. **Nested primitives.** "Hierarchical armature" could suggest nesting, but
    the example uses `parent = ...`. Primitives cannot nest.

### Statements

15. **`0.72 [0.0 .. 1.0]`.** After a parameter's default, `[` could index the
    value or open its bounds. It always opens the bounds. Write
    `(radii[1]) [0 .. 1]` to index.
16. **`at t = 0.25 (side: left)`.** After an override's position, `(` could call
    the value or open the options. It always opens the options. Write
    `(f(x)) (side: left)` to call.
17. **Bounds and `rand`.** Each is optional, and they may come in either order.
    Defaults and range ends can be any expression. The parser does not check
    that a default lies within its bounds.
18. **`..`.** It works only inside bounds and `rand(...)`. It is not a general
    operator.
19. **Compound operators.** The examples show only `-=` and `*=`, in `react` and
    `override`. The parser also takes `+=` and `/=`, and allows all four on any
    property so that a creature can adjust what it inherits. A parameter's
    default can only be set with `=`.
20. **The `t` in `params(t)` and `at t =`.** It could be a name of the author's
    choosing. The parser requires `t`, which is what the prose always uses.
21. **`layer("...") = ...`.** Assigning to a call is unusual. Any path is
    accepted on the left in `react`, calls included, and deciding which calls
    make sense is left to a later stage.

### Expressions

22. **`(a)` or `(a, b)`.** Parentheses group one value. A comma makes a tuple,
    including `(a,)`.
23. **Named arguments.** `bell(t, center: 0.25)` mixes both kinds. The parser
    accepts them in any order.
24. **Operators.** Only `+`, `-` and `*` appear in examples. The parser adds `/`.
    There are no comparisons, conditionals, `%` or powers.
25. **`left`, `pale_skin`, `tension`.** An option, a material and a live field
    all look like plain names. The tree calls each a name, and telling them
    apart is left to name resolution.

## Inheritance

`flesh-creature` follows these rules. They are its choices, not the
specification's.

A trait is a partial creature, layered on top of a base:

```
trait trait_emaciated {
  materials {
    pale_skin { roughness += 0.1 }
  }
  anatomy {
    spline spine { radius *= 0.8 }
  }
}

creature ghoul : base_biped + trait_emaciated {
  anatomy {
    spline spine { softness = 0.05 }
  }
}
```

1. Layers apply from left to right, and the creature's own body goes last. Here
   that is `base_biped`, then `trait_emaciated`, then `ghoul`.
2. A block with the same name as an earlier one changes it. Properties it does
   not mention stay as they were. A new name adds a new block.
3. `=` replaces the value so far, so the last layer to set a property wins, and
   what a creature sets for itself always wins.
4. A trait's `*=`, `+=`, `-=` and `/=` wait until the creature that lists it has
   its own body, so the trait changes that body too. Several traits can each
   shrink the same radius. On a list, they apply to every element.
5. A compound operator on something the creature does not have is skipped with a
   notice. Any trait can go on any monster, even one without the parts it
   changes.
6. A primitive replaces an earlier one that has its name and a different type.
7. A parameter replaces the inherited one of the same name. Bounds or `rand`
   that it leaves out are kept.
8. Reactions from every layer run, in layer order.
9. The list can mix creatures and traits freely. A creature in the list brings
   everything it inherits. One that is inherited twice counts once.
10. A base that no loaded file declares is looked for in the same folder, in a
    file with its name. If it is not there, the creature loads without it.

## Sliders

A creature can bring its own sliders, each with a name and what it does to this body. The
viewport writes them when the artist reshapes the creature and names that, so nobody has to
type this.

```
sliders {
  claws {
    label = "Long claws"           // what the panel says
    group = "Hands"                // the title it goes under, if any
    value = 0.4                    // where it stands
    range = [-1, 1]
    index.stretch *= [1, 1, 1, 1.6]  // one per point
    index.radius  *= [1, 1, 1, 0.8]
    index.turn    += [(0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 20deg)]
    index.start   += (0, 0.01, 0)
  }
}
```

- Each line says what happens at 1. `+=` and `-=` are taken times the value, and `*=` and
  `/=` to the power of it. So a slider does nothing at 0, half of it and then the other
  half is the whole, and below 0 it does the opposite. No size ever gets below 0.
- Sliders add up in any order. They change what `anatomy` says, and `react` comes after them.
- `stretch`, `turn` and `start` of a limb work on its `points`: how much longer the way
  to each point gets, how far it turns with all beyond it, and how far the first point moves.
  The first way is the one from the parent. `stretch *= 1.3` goes for all of them. Because they
  are relative, the limb can be reshaped later and the slider still fits.
- A list for `radius`, `crease`, `wring` and the like is spread evenly along the limb. A limb can
  have more numbers than the slider, or fewer, and keeps the finer of the two.
- Sculpting, scars and paint can go with a slider too. Those are in the `carving` block, where the
  line of such a stroke ends in `slider` and the slider's name.
- `label`, `group` and `range` can be left out. The range is `[-1, 1]` then.
- A slider cannot add or remove parts or joints, or change colors and other things without a
  number.
- A name in `sliders` never gets in the way of one in a formula. For a number that formulas
  use, there is `params`. Those show up as sliders too.
- A creature that starts from another gets its sliders, and only has to say where they stand:
  `sliders { claws { value = 1 } }`.

The rest of the file always describes the creature with all of these at 0. Moving a slider
changes its `value` and nothing else.

## Units and real size

Lengths are in meters. A number can say another unit itself, as in `radius = 12mm`. There are
`mm`, `cm`, `m`, `in` and `ft`. A tool that changes such a number writes it in meters.

```
size {
  scale = 50      // the real creature is 50 times as large as the numbers in this file
  unit = "ft"     // what the artist sees its size in. Left out, the viewport picks
}
```

A creature is always sculpted at about the size of a person, and `scale` makes it a kaiju or a
bug. So brushes, blends and strokes work the same on all of them, and another size changes one
line. Exports are at the real size. A unit on a number does not change with `scale`: at a scale
of 50, `12mm` is 60 cm of kaiju. Sizes far from that of a person belong in `scale`, because
numbers such as `points = [(0, 0, 0), (0, 80m, 0)]` give blends and brushes that do not fit.

## Splines and bones

The specification's example leaves these open:

1. A `spline` curves through every point in `points`, in meters, with y up. A
   `bone` takes the same properties and runs straight from point to point, with a
   joint at each. Limbs pulled out in the viewport are bones.
2. `radius`, `aspect`, `pinch` and `flatten` take one number for the whole limb
   or a list spread evenly along it. The list need not match the points. `aspect` is
   width over depth: above 1 is wide and flat, below 1 deep and narrow.
3. Without a `parent`, the points are positions in the world. With one, they are
   offsets from it. `spine` is where the parent starts, `spine.tip` is its end,
   and `spine.points[1]` is a point along it. `spine.points[1.5]` is halfway from
   there to the next, and a limb attached there keeps its place on the way when
   either point moves.
4. One limb without a parent is the root, and every other needs a parent.
5. A `bone` with a parent has its own thickness from the first point on. A
   `spline` tapers from its parent's thickness to its own first point.
6. `muscle` puts a muscle on each bone of a `bone`, relative to the thickness of the
   limb: `[1.25, 0]` is a bulky first bone and a plain second one. Bones past the end of
   the list have none, and one number goes for all. Each muscle pulls on the bone after
   its own, and bunches up when that one closes. Curves cannot have any yet.
7. `tone` is how firm the flesh is that folds at each point, from 0 to 1. One number
   goes for all, and a list is spread along the limb like `radius`. Soft flesh squashes
   into rolls. Past 0.5, which is the default, it also stops the bend.
8. `loose` is how much a limb lags behind and whips when the body moves, from 0, which it
   is without this, to 1. A list makes some of its points looser than others.
9. `front` is the way that the front of the limb faces, and so which way it is wide when
   `aspect` is not 1. Without it that is `(0, 0, 1)`, straight ahead. The viewport writes
   it when a limb slides to another side of the body.
10. `turns` is how each point turns: `[free, lock, hinge(0, 0, 140deg), cone(60deg)]`. One
    goes for all, and points past the end of the list are free.
    - `hinge(way, open, closed)` bends one way. `open` is 0 or less and `closed` 0 or more,
      counted from rest. `hinge(way, open, closed, give, twist)` also gives that far to
      either side, and turns that far about itself. The bend turns along with that, like a
      wrist whose hand is turned over. A sixth number, 0, keeps it where it was, like an
      elbow.
    - `cone(width)` swings that far from rest. `cone(width, way, lean)` leans the middle of
      the cone, and a fourth number limits the twist.
    - A `way` is an angle around the limb beyond the point, from its front.
    - Rest is always within the limits. On a `spline`, the curve after a point that is
      limited or locked is stiff.
11. `glide` is how far the whole limb slides over the skin of what it grows from, in meters.
    It needs a parent, and its first point has to be off the middle of the parent.
12. `skin` shapes the flesh of a `bone` freely: a list of rows of numbers that the radius is
    multiplied by. The rows are spread evenly over the points, from the first to the last.
    Each goes around the limb, from the front over the side and the back and to the front
    again: over the creature's left on a limb that runs upward. All rows have equally many
    numbers, from 4 to 48, and there are 2 to 64 rows. The flesh is smooth between them, and
    runs across the joints without a seam. `aspect`, `pinch` and `flatten` come on top.
13. `crease` is how deep the skin creases at each point, from 0, which it is without this, to
    1. One number goes for all, and a list is spread along the limb like `radius`. Only
    points that bend something have creases, and which side they are on goes by the point's
    `turns`, or else by how the limb bends at rest. A straight joint that turns any way has
    rings.
14. `wring` is how much of the twist at each point wrings the limb before it, from 0 to 1,
    which it is without this. At 1 the flesh turns in proportion from the point before to
    this one, like a forearm when the hand turns over. At 0 all of the twist is right at the
    point. One number goes for all, and a list is spread along the limb like `radius`.

### The bones inside

Every limb has a hard bone in it, whether or not the file says so. It only shows when the
artist looks at the bones.

1. `core` is how thick it is, as a share of the flesh, from 0.02 to 1. Without it that is 0.4.
   One number goes for all, and a list is spread along the limb like `radius`.
2. `core_aspect` is how wide it is for its depth, like `aspect`. A shoulder blade is wide and
   flat.
3. `segments` divides it, like a backbone into vertebrae: `segments = 12` are equally long, and
   `segments = [1, 1.4, 0.8]` says how long each is next to the others. Together they are
   always as long as the limb, so when one grows the others shrink. They bend with the limb and
   are not joints. Up to 200.

A limb that is `solid` is hard all the way through and ignores these.

### What is exported

1. `secondary = true` keeps the bones of a limb out of the exported skeleton. In the
   viewport it works like any other: muscles hold on to it, and flesh follows it. Only that
   one limb is secondary, not what grows from it. The limb without a parent never is.
2. `export` is the name of the layer that a limb, plate, rod or head is exported in, such as
   `bones`. Without it, the exporter decides.

### Solid limbs

Any `bone` can be hard instead of flesh. There are no kinds of limb: a claw, a horn or a
blade is a mix of these, and each goes for the whole limb except `solid`.

1. `solid` is how little it bends, from 0, which is flesh, to 1. A list is spread along the
   limb like `radius`, so that a toe can end in a claw. A bone is solid from its own point on.
2. `sharp` is how much it narrows to a tip, and `full` how long it stays thick on the way,
   both from 0 to 1.
3. `width` squeezes it from the sides below 1 and flattens it above. `hollow` flattens its
   back, from 0 to 1.
4. `hook` is the way it bends to, and how far, up to a length of 1. The tip stays in place.
5. `cover` is how far the skin climbs over its root. At 1 all of it is under the skin.
6. `bulge` is how far the flesh swells up in a ring around its root, from 0 to 1, with a seam
   right at it. That is what makes a nail, a claw or a horn look set in the flesh.
7. `ridges` is how deep the grooves around it are, from 0 to 1, and `rings` how many there are
   along it, up to 60. Without `ridges` there are none.
8. `color` is a color such as `#33261C`, and `shine` goes from 0 to 1.
9. `fade` is how much of `tip_color` there is at its end, from 0 to 1. `mottle` is how uneven
   the color is, from 0 for flat to 1 for dark and light blotches. Without them it is one flat
   color.

## Pieces

A piece is a file like any other, in a folder where the app looks for them: `pieces` next to
the program or above it, or `Documents/FleshCarver/Pieces`. A new file there is one more
piece, and the app knows nothing about any of them.

1. Its first limb stands for the body, and is never copied. The limbs that grow from it go
   on the creature, with all that is on them and holds on to nothing else.
2. The pull goes from where its next limb starts to where that one ends. The piece is turned
   and scaled to fit.
3. A pair such as `horn_left` and `horn_right` stays a pair in the middle of a body.
4. With a `fan` in it, a file is a recipe instead: limbs side by side, made to measure.

```
creature hand {
  anatomy {
    fan hand {
      bones  = 5
      joints = 3
      spread = 0.75
      skin   = 0.42
    }
  }
}
```

`bones` is how many there are, up to 12, and `joints` how many bones are in each, up to 4.
`spread` is the angle from the first to the last. `thick` is how thick they are for their
length, `taper` how thick they end, and `root` how far apart the outer ones start, for their
length too. `round` makes the outer ones shorter, and `slant` the last ones. `skin` is how far
out the skin between them goes, and `hollow` how hollow its edge is. `heads = true` puts a head
on each. All of them can be left out.

## Muscles between bones

A `muscle` runs from one place on the body to another. The viewport writes these when one
is strung. It bunches up when its ends come closer, and thins when they part.

1. `from` and `to` are the places on limbs that it holds on to, such as
   `arm.points[0.3]`. Each end moves with the bone there. `from_offset` and `to_offset`
   lead from there to the resting skin, in the bone's own directions: sideways, along
   it, and out of its front.
2. `thickness` is the radius of its ends, in meters.
3. `shape` is a list of how thick it is in between: `[(0.3, 0.05), (0.7, 0.02)]` is a
   bulge of 5 cm three tenths of the way along, and 2 cm at seven tenths. It is the
   radius on the resting body.
   `bends = [(0.3, 0.2)]` takes the muscle aside three tenths of the way along, by a fifth
   of the way between its ends. That steers it around things. Older files say that with a
   third number in `shape`, as in `(0.3, 0.05, 0.2)`.
4. `flat` goes from 0, a round cord, to 1, a broad band.
5. `tone` is how hard it bunches up, from 0 to 1. Without it that is 0.5.
6. `wide = [3, 0.8]` makes the two ends three times as wide and four fifths as wide as
   `flat` does, and no thicker. That is how strands side by side close up into one sheet.
   Without it both are 1.
7. `soft` is how softly it goes over into what it lies on, from 0, which leaves a groove
   around it and is the default, to 1, which only shows as form.
8. `taut` makes it work like a tendon, from 0 to 1. It lies deeper in the skin, stands out
   where its joints bend toward it, and fades where they bend away. Without it that is 0.
9. `blocks = 4` cuts it across into four blocks, like the muscles of a belly.
10. `layer = 2` lays it on top of the muscles on layer 1, which lie on the bones. There can
   be 8 layers.
11. Muscles with the same `group`, which can be any name, are selected and moved together.
12. Cutting off a limb takes the muscles on it away too.

## Fusing

Flesh melts where it is connected: around the joint that two bones share, and near the
place where a limb leaves the body. Everywhere else it only touches. `fuse fuse1 { parts =
[arm_left, body] }` melts two limbs together wherever they meet. The viewport writes this
too. A limb can be fused with itself. `parts` can hold more than two limbs, and then each of
them melts with all the others. Cutting off a limb takes it out of the list, and a `fuse` with
less than two goes away.

`bond bond1 { parts = [arm_left, arm_right] }` ties the ends of two limbs together, like hands
that have grown into one lump. The ends stay to each other as they are at rest, however the
limbs are posed. It says nothing about the flesh, so fuse the limbs too if they should melt.
Neither limb can hang on the other.

## Skin between limbs

A `tarp` with two sides is thin skin that hangs between two limbs, like that of a fin or a
bat's wing. The viewport writes one for each gap between the bones of a hand or fin, which
are `bone`s like any others.

1. `from` and `to` are its two sides. Each is a pair of places on one limb, such as
   `[ray1.points[0], ray1.points[1.8]]`, and follows that limb from the first to the second.
2. `thickness` is half of how thick it is at the start, in meters.
3. `hollow` is how far its free edge is scooped out between the limbs, from 0 to 1.
4. Skin ends where a limb was cut, and goes when nothing is left of one of its sides.

The Web tool draws its sides on the skin, so they can run along anything:

```
tarp skin1 {
  from         = [body.points[0.2], body.points[0.8]]
  from_offsets = [(0.08, 0, 0.01), (0.07, 0, 0.01)]
  to           = [arm.points[0.4], arm.points[1.2]]
  to_offsets   = [(0, -0.03, 0.01), (0, -0.02, 0)]
  thickness    = 0.02
  hollow       = 0.4
}
```

5. `from_offsets` and `to_offsets` say how far each place is from the bone, in the bone's own
   directions, as with muscles. Then a side has 2 to 16 places, on any limbs, and runs
   straight from one to the next.
6. `edge` in place of `to` and `to_offsets` is a free edge, like that of a fin or crest. It has
   an offset for each place in `from`. `hollow` then rounds the edge outward.
7. Thick skin gets thinner toward its free edge and melts softly into the body.

A `tarp` without `from` cannot be drawn yet.

## Heads

A `head` puts one smooth skin over a straight limb, such as a `bone` with two points, or
over the last bone of a longer one. It can have any shape, and it does not have to be a
head. The nose is at the limb's end, and the neck melts into the back.

```
bone snout {
  parent = neck.points[1]
  points = [(0, 0, 0), (0, -0.02, 0.25)]
  radius = 0.02
}
head face {
  parent = snout.points[1]
  skin = [
    [0.21, 0.22, 0.24, 0.22, 0.2],
    [0.22, 0.24, 0.27, 0.24, 0.21],
    [0.12, 0.13, 0.14, 0.13, 0.12],
    [0.1, 0.1, 0.11, 0.1, 0.1],
  ]
  ends = [0.2, 0.12]
}
```

1. `parent` is the end of the limb that it covers. Its length sets the size of the head,
   and all the numbers below are relative to that.
2. `skin` says how far the skin is from the line through the head. Each row goes from the
   top around one side to the bottom, and the rows go from the back to the nose. All have
   as many numbers, from 4 to 65, and there are 4 to 96 rows. The skin is smooth between
   them, and the same on both sides.
3. `ends` is how much of the length rounds off at the back and at the nose, `[0.15, 0.12]`
   unless it says so.
4. `overhang` is how far the skin sticks out behind the bone and past its end, `[0.16, 0]`
   unless it says so.
5. `up` is which way the top of the head faces at rest, `(0, 1, 0)` unless it says so.
6. `softness` is how broadly the neck melts into it. It is 0.12 unless it says so.

Files from before heads had a `skin` name a piece instead, as `shape = deer`, or nothing,
which means the same. The skin then comes from the first head in the file `deer.flesh` in
the folder `pieces`. Their `pulls` are 60 numbers that change that skin.

A head has a mouth as soon as one of these is there. Angles are in radians.

1. `mouth_line` is how far the line of the mouth goes down from the hinge of the jaw to the
   nose. It is 0.03 unless it says so.
2. `mouth_corner` is how far along the head its corners are, up to 0.95, which leaves no
   mouth. It is 0.58 unless it says so.
3. `mouth_open` is how far the jaw is open, from 0 to 1.1.
4. `mouth_smile` bends the front of the lips down below the corners, from 0 for straight to
   1. Below 0 bends it up.
5. `teeth_count` is how many teeth each side of each jaw has, from 0 to 20. It is 9 unless
   it says so.
6. `teeth_length` is how long they are, 0.035 unless it says so.
7. `teeth_fangs` is how much longer the fangs are than the rest, from 0 to 1. It is 0.5
   unless it says so.
8. `mouth_hinge` is where the jaw hangs, along from the back of the head and up from the
   line through it. It is `[0.27, -0.05]` unless it says so.
9. `mouth_lips` bends the line of the lips. The numbers are how far up it goes, evenly from
   the corner to the front, on a smooth curve. There are up to 20, and at least 4.
10. `mouth_overbite` is how far the upper teeth hang outside the lower lip, from 0 to 1.
11. `mouth_tongue` is how thick the tongue on the floor of the mouth is, from 0 for none to
    1. `mouth_full` is how full and round the lips are, from 0 for skin on
    skin to 2, and 1 is as usual. `mouth_color` is the color of all that is behind the
    lips, such as `#5f1a22`, and `teeth_color` that of the tips of the teeth.
12. `teeth_thickness` is how thick the teeth are for their length. 1 is as usual.
13. `teeth_lean` is how far the teeth lean out of the mouth, in radians. Below zero they
    lean in.
14. `teeth_uneven` is how much each tooth differs from the next in place, length and lean,
    from 0 to 1.
15. `teeth_upper` and `teeth_lower` are how much longer each tooth is than the rest says,
    from the corner to the front. The last number goes for all that are left.

## Eyes

An `eye` opens in the skin, which flows into its lids. It stays on the skin when that
changes shape.

```
eye eye1_left {
  parent = snout.points[0.4]
  toward = (0.9, 0, 0.4)
  size = 0.02
  open = 0.8
  tilt = 0.2
  pupil = slit
}
```

1. `parent` is a place on a limb, and `toward` is which way the eye is from there. It is in
   the bone's own frame, like a plate's `outline`: side, along, front.
2. `size` is the radius of the ball in meters.
3. `open` goes from 0 for shut to 1 for wide open. It is 0.75 unless it says so.
4. `tilt` turns the front corner down, in radians, which looks angry. Below 0 looks sad.
5. `pupil` is `round`, `slit` or `bar`.
6. `rim` holds 3 to 16 points on the edge when it is wide open, counterclockwise around the
   middle. The first number goes to the front of the creature, or to its middle if the eye
   faces ahead, and the second goes up. Both are relative to `size`, and no point is further
   than 1 from the middle. The third is how sharp the corner is, from 0 to 1.
7. `lids` is how many there are, from 0 to 8, evenly around. It is 2 unless it says so.
   `lids_from` is the angle that the first one comes from: 0 is the front and `90deg`,
   which it is by default, is up. `meet` moves the line where two lids meet toward the
   first one, or away from it below 0.
8. `ball = false` leaves the opening empty, and `depth` is how deep it is then.
9. `sunk` is how far the middle is under the skin: 0.5 for a ball and 0.9 for a hole by
   default.
10. `look_front` and `look_up` turn the ball, in radians. `bulge` pushes its front out, from
    0 to 1. `iris` and `white` are its colors, such as `#c08030`.

This is a gill:

```
eye gill {
  parent = neck.points[0.5]
  toward = (1, 0, 0)
  size = 0.03
  ball = false
  lids = 1
  lids_from = 0
  rim = [(0.3, 0, 0), (0, 0.9, 1), (-0.4, 0, 0), (0, -0.9, 1)]
}
```

A pose in the `carving` block opens all lids of an eye with `open gill 0.2`, one of them with
`open gill.lid1 0.2`, and turns its ball with `open eye1_left.look_front 0.3` and
`look_up`.

## Hides

A `hide` lays pieces side by side all over the skin: scales, studs, cobbles, shingles, bark.
They go along when the creature moves.

```
hide hide1 {
  on = [tail, leg_left, leg_right]
  size = (0.05, 0.02, 0.03)
  long = 1.4
  color = (#3b3a26, #5d5836, #a39a6b)
  mark = #26231a
  marks = 0.4
  bands = 0.8
}
```

1. `on` lists the limbs that wear it. A hide without it, or with an empty list, is worn by
   all limbs that are in no other. A limb in several wears the first.
2. Each of these is one value for all of the skin, or three: for the upper side, the flanks
   and the underside. Numbers go from 0 to 1 where nothing else is said.
   - `size` is how wide a piece is in meters. 0 leaves the skin bare. `long` is its length
     along the limb relative to that, from 0.2 to 5.
   - `square` goes from round to cornered, and `stagger` up to 0.5 shifts every other row,
     like bricks. `uneven` lets them stray and differ in size.
   - `gap` is how broad the grooves are, and `dirt` how dark.
   - `relief` is how high a piece stands relative to its size, `dome` how round its top is,
     `ridge` up to 3 how high its keel is, and `rough` how cracked it is. `lean` raises the
     far edge, so that it seems to lie over the next.
   - `color` is that of the skin, `mark` that of its spots, and `marks` how many there are.
     `speckle` turns the spots from whole pieces into fine specks that get denser.
3. `mark_size` is how large the spots are in meters. `bands` turns them into bands around
   the limb.
4. `painted = [scales]` lists masks of the `carving` block, and the hide is only there where
   one of them has paint. Where the paint is thin, pieces are smaller, flatter and fewer.
   On top of a hide without it, it takes the place of that. `on` counts as well.
5. `edges = (0.6, -0.6)` says how far up the skin has to face to be the upper side, and
   below which it is the underside, from 1 for straight up to -1.

## Expressions

22. **`(a)` or `(a, b)`.** Parentheses group one value. A comma makes a tuple,
    including `(a,)`.
23. **Named arguments.** `bell(t, center: 0.25)` mixes both kinds. The parser
    accepts them in any order.
24. **Operators.** Only `+`, `-` and `*` appear in examples. The parser adds `/`.
    There are no comparisons, conditionals, `%` or powers.
25. **`left`, `pale_skin`, `tension`.** An option, a material and a live field
    all look like plain names. The tree calls each a name, and telling them
    apart is left to name resolution.

## Inheritance

`flesh-creature` follows these rules. They are its choices, not the
specification's.

A trait is a partial creature, layered on top of a base:

```
trait trait_emaciated {
  materials {
    pale_skin { roughness += 0.1 }
  }
  anatomy {
    spline spine { radius *= 0.8 }
  }
}

creature ghoul : base_biped + trait_emaciated {
  anatomy {
    spline spine { softness = 0.05 }
  }
}
```

1. Layers apply from left to right, and the creature's own body goes last. Here
   that is `base_biped`, then `trait_emaciated`, then `ghoul`.
2. A block with the same name as an earlier one changes it. Properties it does
   not mention stay as they were. A new name adds a new block.
3. `=` replaces the value so far, so the last layer to set a property wins, and
   what a creature sets for itself always wins.
4. A trait's `*=`, `+=`, `-=` and `/=` wait until the creature that lists it has
   its own body, so the trait changes that body too. Several traits can each
   shrink the same radius. On a list, they apply to every element.
5. A compound operator on something the creature does not have is skipped with a
   notice. Any trait can go on any monster, even one without the parts it
   changes.
6. A primitive replaces an earlier one that has its name and a different type.
7. A parameter replaces the inherited one of the same name. Bounds or `rand`
   that it leaves out are kept.
8. Reactions from every layer run, in layer order.
9. The list can mix creatures and traits freely. A creature in the list brings
   everything it inherits. One that is inherited twice counts once.
10. A base that no loaded file declares is looked for in the same folder, in a
    file with its name. If it is not there, the creature loads without it.

## Sliders

A creature can bring its own sliders, each with a name and what it does to this body. The
viewport writes them when the artist reshapes the creature and names that, so nobody has to
type this.

```
sliders {
  claws {
    label = "Long claws"           // what the panel says
    group = "Hands"                // the title it goes under, if any
    value = 0.4                    // where it stands
    range = [-1, 1]
    index.stretch *= [1, 1, 1, 1.6]  // one per point
    index.radius  *= [1, 1, 1, 0.8]
    index.turn    += [(0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 20deg)]
    index.start   += (0, 0.01, 0)
  }
}
```

- Each line says what happens at 1. `+=` and `-=` are taken times the value, and `*=` and
  `/=` to the power of it. So a slider does nothing at 0, half of it and then the other
  half is the whole, and below 0 it does the opposite. No size ever gets below 0.
- Sliders add up in any order. They change what `anatomy` says, and `react` comes after them.
- `stretch`, `turn` and `start` of a limb work on its `points`: how much longer the way
  to each point gets, how far it turns with all beyond it, and how far the first point moves.
  The first way is the one from the parent. `stretch *= 1.3` goes for all of them. Because they
  are relative, the limb can be reshaped later and the slider still fits.
- Sculpting, scars and paint can go with a slider too. Those are in the `carving` block, where the
  line of such a stroke ends in `slider` and the slider's name.
- `label`, `group` and `range` can be left out. The range is `[-1, 1]` then.
- A slider cannot add or remove parts or joints, or change colors and other things without a
  number.
- A name in `sliders` never gets in the way of one in a formula. For a number that formulas
  use, there is `params`. Those show up as sliders too.
- A creature that starts from another gets its sliders, and only has to say where they stand:
  `sliders { claws { value = 1 } }`.

The rest of the file always describes the creature with all of these at 0. Moving a slider
changes its `value` and nothing else.

## Units and real size

Lengths are in meters. A number can say another unit itself, as in `radius = 12mm`. There are
`mm`, `cm`, `m`, `in` and `ft`. A tool that changes such a number writes it in meters.

```
size {
  scale = 50      // the real creature is 50 times as large as the numbers in this file
  unit = "ft"     // what the artist sees its size in. Left out, the viewport picks
}
```

A creature is always sculpted at about the size of a person, and `scale` makes it a kaiju or a
bug. So brushes, blends and strokes work the same on all of them, and another size changes one
line. Exports are at the real size. A unit on a number does not change with `scale`: at a scale
of 50, `12mm` is 60 cm of kaiju. Sizes far from that of a person belong in `scale`, because
numbers such as `points = [(0, 0, 0), (0, 80m, 0)]` give blends and brushes that do not fit.

## Splines and bones

The specification's example leaves these open:

1. A `spline` curves through every point in `points`, in meters, with y up. A
   `bone` takes the same properties and runs straight from point to point, with a
   joint at each. Limbs pulled out in the viewport are bones.
2. `radius`, `aspect`, `pinch` and `flatten` take one number for the whole limb
   or a list spread evenly along it. The list need not match the points. `aspect` is
   width over depth: above 1 is wide and flat, below 1 deep and narrow.
3. Without a `parent`, the points are positions in the world. With one, they are
   offsets from it. `spine` is where the parent starts, `spine.tip` is its end,
   and `spine.points[1]` is a point along it. `spine.points[1.5]` is halfway from
   there to the next, and a limb attached there keeps its place on the way when
   either point moves.
4. One limb without a parent is the root, and every other needs a parent.
5. A `bone` with a parent has its own thickness from the first point on. A
   `spline` tapers from its parent's thickness to its own first point.
6. `muscle` puts a muscle on each bone of a `bone`, relative to the thickness of the
   limb: `[1.25, 0]` is a bulky first bone and a plain second one. Bones past the end of
   the list have none, and one number goes for all. Each muscle pulls on the bone after
   its own, and bunches up when that one closes. Curves cannot have any yet.
7. `tone` is how firm the flesh is that folds at each point, from 0 to 1. One number
   goes for all, and a list is spread along the limb like `radius`. Soft flesh squashes
   into rolls. Past 0.5, which is the default, it also stops the bend.
8. `loose` is how much a limb lags behind and whips when the body moves, from 0, which it
   is without this, to 1. A list makes some of its points looser than others.
9. `front` is the way that the front of the limb faces, and so which way it is wide when
   `aspect` is not 1. Without it that is `(0, 0, 1)`, straight ahead. The viewport writes
   it when a limb slides to another side of the body.
10. `turns` is how each point turns: `[free, lock, hinge(0, 0, 140deg), cone(60deg)]`. One
    goes for all, and points past the end of the list are free.
    - `hinge(way, open, closed)` bends one way. `open` is 0 or less and `closed` 0 or more,
      counted from rest. `hinge(way, open, closed, give, twist)` also gives that far to
      either side, and turns that far about itself. The bend turns along with that, like a
      wrist whose hand is turned over. A sixth number, 0, keeps it where it was, like an
      elbow.
    - `cone(width)` swings that far from rest. `cone(width, way, lean)` leans the middle of
      the cone, and a fourth number limits the twist.
    - A `way` is an angle around the limb beyond the point, from its front.
    - Rest is always within the limits. On a `spline`, the curve after a point that is
      limited or locked is stiff.
11. `glide` is how far the whole limb slides over the skin of what it grows from, in meters.
    It needs a parent, and its first point has to be off the middle of the parent.
12. `skin` shapes the flesh of a `bone` freely: a list of rows of numbers that the radius is
    multiplied by. The rows are spread evenly over the points, from the first to the last.
    Each goes around the limb, from the front over the side and the back and to the front
    again: over the creature's left on a limb that runs upward. All rows have equally many
    numbers, from 4 to 48, and there are 2 to 64 rows. The flesh is smooth between them, and
    runs across the joints without a seam. `aspect`, `pinch` and `flatten` come on top.
13. `crease` is how deep the skin creases at each point, from 0, which it is without this, to
    1. One number goes for all, and a list is spread along the limb like `radius`. Only
    points that bend something have creases, and which side they are on goes by the point's
    `turns`, or else by how the limb bends at rest. A straight joint that turns any way has
    rings.
14. `wring` is how much of the twist at each point wrings the limb before it, from 0 to 1,
    which it is without this. At 1 the flesh turns in proportion from the point before to
    this one, like a forearm when the hand turns over. At 0 all of the twist is right at the
    point. One number goes for all, and a list is spread along the limb like `radius`.

### What is exported

1. `secondary = true` keeps the bones of a limb out of the exported skeleton. In the
   viewport it works like any other: muscles hold on to it, and flesh follows it. Only that
   one limb is secondary, not what grows from it. The limb without a parent never is.
2. `export` is the name of the layer that a limb, plate, rod or head is exported in, such as
   `bones`. Without it, the exporter decides.

### Solid limbs

Any `bone` can be hard instead of flesh. There are no kinds of limb: a claw, a horn or a
blade is a mix of these, and each goes for the whole limb except `solid`.

1. `solid` is how little it bends, from 0, which is flesh, to 1. A list is spread along the
   limb like `radius`, so that a toe can end in a claw. A bone is solid from its own point on.
2. `sharp` is how much it narrows to a tip, and `full` how long it stays thick on the way,
   both from 0 to 1.
3. `width` squeezes it from the sides below 1 and flattens it above. `hollow` flattens its
   back, from 0 to 1.
4. `hook` is the way it bends to, and how far, up to a length of 1. The tip stays in place.
5. `cover` is how far the skin climbs over its root. At 1 all of it is under the skin.
6. `bulge` is how far the flesh swells up in a ring around its root, from 0 to 1, with a seam
   right at it. That is what makes a nail, a claw or a horn look set in the flesh.
7. `ridges` is how deep the grooves around it are, from 0 to 1, and `rings` how many there are
   along it, up to 60. Without `ridges` there are none.
8. `color` is a color such as `#33261C`, and `shine` goes from 0 to 1.
9. `fade` is how much of `tip_color` there is at its end, from 0 to 1. `mottle` is how uneven
   the color is, from 0 for flat to 1 for dark and light blotches. Without them it is one flat
   color.

## Pieces

A piece is a file like any other, in a folder where the app looks for them: `pieces` next to
the program or above it, or `Documents/FleshCarver/Pieces`. A new file there is one more
piece, and the app knows nothing about any of them.

1. Its first limb stands for the body, and is never copied. The limbs that grow from it go
   on the creature, with all that is on them and holds on to nothing else.
2. The pull goes from where its next limb starts to where that one ends. The piece is turned
   and scaled to fit.
3. A pair such as `horn_left` and `horn_right` stays a pair in the middle of a body.
4. With a `fan` in it, a file is a recipe instead: limbs side by side, made to measure.

```
creature hand {
  anatomy {
    fan hand {
      bones  = 5
      joints = 3
      spread = 0.75
      skin   = 0.42
    }
  }
}
```

`bones` is how many there are, up to 12, and `joints` how many bones are in each, up to 4.
`spread` is the angle from the first to the last. `thick` is how thick they are for their
length, `taper` how thick they end, and `root` how far apart the outer ones start, for their
length too. `round` makes the outer ones shorter, and `slant` the last ones. `skin` is how far
out the skin between them goes, and `hollow` how hollow its edge is. `heads = true` puts a head
on each. All of them can be left out.

## Muscles between bones

A `muscle` runs from one place on the body to another. The viewport writes these when one
is strung. It bunches up when its ends come closer, and thins when they part.

1. `from` and `to` are the places on limbs that it holds on to, such as
   `arm.points[0.3]`. Each end moves with the bone there. `from_offset` and `to_offset`
   lead from there to the resting skin, in the bone's own directions: sideways, along
   it, and out of its front.
2. `thickness` is the radius of its ends, in meters.
3. `shape` is a list of how thick it is in between: `[(0.3, 0.05), (0.7, 0.02)]` is a
   bulge of 5 cm three tenths of the way along, and 2 cm at seven tenths. It is the
   radius on the resting body.
   `bends = [(0.3, 0.2)]` takes the muscle aside three tenths of the way along, by a fifth
   of the way between its ends. That steers it around things. Older files say that with a
   third number in `shape`, as in `(0.3, 0.05, 0.2)`.
4. `flat` goes from 0, a round cord, to 1, a broad band.
5. `tone` is how hard it bunches up, from 0 to 1. Without it that is 0.5.
6. `wide = [3, 0.8]` makes the two ends three times as wide and four fifths as wide as
   `flat` does, and no thicker. That is how strands side by side close up into one sheet.
   Without it both are 1.
7. `soft` is how softly it goes over into what it lies on, from 0, which leaves a groove
   around it and is the default, to 1, which only shows as form.
8. `taut` makes it work like a tendon, from 0 to 1. It lies deeper in the skin, stands out
   where its joints bend toward it, and fades where they bend away. Without it that is 0.
9. `blocks = 4` cuts it across into four blocks, like the muscles of a belly.
10. `layer = 2` lays it on top of the muscles on layer 1, which lie on the bones. There can
   be 8 layers.
11. Muscles with the same `group`, which can be any name, are selected and moved together.
12. Cutting off a limb takes the muscles on it away too.

## Fusing

Flesh melts where it is connected: around the joint that two bones share, and near the
place where a limb leaves the body. Everywhere else it only touches. `fuse fuse1 { parts =
[arm_left, body] }` melts two limbs together wherever they meet. The viewport writes this
too. A limb can be fused with itself. `parts` can hold more than two limbs, and then each of
them melts with all the others. Cutting off a limb takes it out of the list, and a `fuse` with
less than two goes away.

`bond bond1 { parts = [arm_left, arm_right] }` ties the ends of two limbs together, like hands
that have grown into one lump. The ends stay to each other as they are at rest, however the
limbs are posed. It says nothing about the flesh, so fuse the limbs too if they should melt.
Neither limb can hang on the other.

## Skin between limbs

A `tarp` with two sides is thin skin that hangs between two limbs, like that of a fin or a
bat's wing. The viewport writes one for each gap between the bones of a hand or fin, which
are `bone`s like any others.

1. `from` and `to` are its two sides. Each is a pair of places on one limb, such as
   `[ray1.points[0], ray1.points[1.8]]`, and follows that limb from the first to the second.
2. `thickness` is half of how thick it is at the start, in meters.
3. `hollow` is how far its free edge is scooped out between the limbs, from 0 to 1.
4. Skin ends where a limb was cut, and goes when nothing is left of one of its sides.

A `tarp` without `from` cannot be drawn yet.

## Heads

A `head` puts one smooth skin over a straight limb, such as a `bone` with two points, or
over the last bone of a longer one. It can have any shape, and it does not have to be a
head. The nose is at the limb's end, and the neck melts into the back.

```
bone snout {
  parent = neck.points[1]
  points = [(0, 0, 0), (0, -0.02, 0.25)]
  radius = 0.02
}
head face {
  parent = snout.points[1]
  skin = [
    [0.21, 0.22, 0.24, 0.22, 0.2],
    [0.22, 0.24, 0.27, 0.24, 0.21],
    [0.12, 0.13, 0.14, 0.13, 0.12],
    [0.1, 0.1, 0.11, 0.1, 0.1],
  ]
  ends = [0.2, 0.12]
}
```

1. `parent` is the end of the limb that it covers. Its length sets the size of the head,
   and all the numbers below are relative to that.
2. `skin` says how far the skin is from the line through the head. Each row goes from the
   top around one side to the bottom, and the rows go from the back to the nose. All have
   as many numbers, from 4 to 65, and there are 4 to 96 rows. The skin is smooth between
   them, and the same on both sides.
3. `ends` is how much of the length rounds off at the back and at the nose, `[0.15, 0.12]`
   unless it says so.
4. `overhang` is how far the skin sticks out behind the bone and past its end, `[0.16, 0]`
   unless it says so.
5. `up` is which way the top of the head faces at rest, `(0, 1, 0)` unless it says so.
6. `softness` is how broadly the neck melts into it. It is 0.12 unless it says so.

Files from before heads had a `skin` name a piece instead, as `shape = deer`, or nothing,
which means the same. The skin then comes from the first head in the file `deer.flesh` in
the folder `pieces`. Their `pulls` are 60 numbers that change that skin.

A head has a mouth as soon as one of these is there. Angles are in radians.

1. `mouth_line` is how far the line of the mouth goes down from the hinge of the jaw to the
   nose. It is 0.03 unless it says so.
2. `mouth_corner` is how far along the head its corners are, up to 0.95, which leaves no
   mouth. It is 0.58 unless it says so.
3. `mouth_open` is how far the jaw is open, from 0 to 1.1.
4. `mouth_smile` bends the front of the lips down below the corners, from 0 for straight to
   1. Below 0 bends it up.
5. `teeth_count` is how many teeth each side of each jaw has, from 0 to 20. It is 9 unless
   it says so.
6. `teeth_length` is how long they are, 0.035 unless it says so.
7. `teeth_fangs` is how much longer the fangs are than the rest, from 0 to 1. It is 0.5
   unless it says so.
8. `mouth_hinge` is where the jaw hangs, along from the back of the head and up from the
   line through it. It is `[0.27, -0.05]` unless it says so.
9. `mouth_lips` bends the line of the lips. The numbers are how far up it goes, evenly from
   the corner to the front, on a smooth curve. There are up to 20, and at least 4.
10. `mouth_overbite` is how far the upper teeth hang outside the lower lip, from 0 to 1.
11. `mouth_tongue` is how thick the tongue on the floor of the mouth is, from 0 for none to
    1. `mouth_full` is how full and round the lips are, from 0 for skin on
    skin to 2, and 1 is as usual. `mouth_color` is the color of all that is behind the lips, such as `#5f1a22`.
12. `teeth_thickness` is how thick the teeth are for their length. 1 is as usual.
13. `teeth_lean` is how far the teeth lean out of the mouth, in radians. Below zero they
    lean in.
14. `teeth_uneven` is how much each tooth differs from the next in place, length and lean,
    from 0 to 1.
15. `teeth_upper` and `teeth_lower` are how much longer each tooth is than the rest says,
    from the corner to the front. The last number goes for all that are left.

## Eyes

An `eye` opens in the skin, which flows into its lids. It stays on the skin when that
changes shape.

```
eye eye1_left {
  parent = snout.points[0.4]
  toward = (0.9, 0, 0.4)
  size = 0.02
  open = 0.8
  tilt = 0.2
  pupil = slit
}
```

1. `parent` is a place on a limb, and `toward` is which way the eye is from there. It is in
   the bone's own frame, like a plate's `outline`: side, along, front.
2. `size` is the radius of the ball in meters.
3. `open` goes from 0 for shut to 1 for wide open. It is 0.75 unless it says so.
4. `tilt` turns the front corner down, in radians, which looks angry. Below 0 looks sad.
5. `pupil` is `round`, `slit` or `bar`.
6. `rim` holds 3 to 16 points on the edge when it is wide open, counterclockwise around the
   middle. The first number goes to the front of the creature, or to its middle if the eye
   faces ahead, and the second goes up. Both are relative to `size`, and no point is further
   than 1 from the middle. The third is how sharp the corner is, from 0 to 1.
7. `lids` is how many there are, from 0 to 8, evenly around. It is 2 unless it says so.
   `lids_from` is the angle that the first one comes from: 0 is the front and `90deg`,
   which it is by default, is up. `meet` moves the line where two lids meet toward the
   first one, or away from it below 0.
8. `ball = false` leaves the opening empty, and `depth` is how deep it is then.
9. `sunk` is how far the middle is under the skin: 0.5 for a ball and 0.9 for a hole by
   default.
10. `look_front` and `look_up` turn the ball, in radians. `bulge` pushes its front out, from
    0 to 1. `iris` and `white` are its colors, such as `#c08030`.

This is a gill:

```
eye gill {
  parent = neck.points[0.5]
  toward = (1, 0, 0)
  size = 0.03
  ball = false
  lids = 1
  lids_from = 0
  rim = [(0.3, 0, 0), (0, 0.9, 1), (-0.4, 0, 0), (0, -0.9, 1)]
}
```

A pose in the `carving` block opens all lids of an eye with `open gill 0.2`, one of them with
`open gill.lid1 0.2`, and turns its ball with `open eye1_left.look_front 0.3` and
`look_up`.

## Expressions

An `expression` is something that the creature can do, such as a snarl, a blink or a breath.
It says what is different when it is fully there. Several can happen at once.

```
expression noseSneer {
  open = [(face, 0.35), (eye1_left, 0.4)]
  bend = [(ear_left.points[1], (0deg, -30deg, 0deg))]
}

tug tug1_left {
  of = noseSneer
  parent = snout.points[0.8]
  at = (0.09, 0.05, 0.8)
  reach = 0.16
  pull = (0, 0.05, -0.01)
}
```

1. `open` lists jaws, eyes, single lids and looks by the names that a pose uses, and how far
   each is open then.
2. `bend` lists points of limbs and how the limb beyond turns there: an axis, as long as the
   angle.
3. A `tug` pulls skin for the expression in `of`. `at` is where it holds the resting skin,
   `reach` how far around that the skin comes along, and `pull` where it goes. It never goes
   further than 0.4 of `reach`.
4. If the limb in `parent` has a `head`, those three are in the head's own frame, relative to
   its length: side, up, and along from 0 at the back to 1 at the nose. Otherwise they are
   from the place on the bone, relative to how thick the limb is there: side, along, front.
5. A tug on a lip leaves the other lip alone. Teeth, eyeballs and plates stay where they are.
6. What the creature does not have does nothing.

A pose in a `carving` block has `express noseSneer 0.8` for how much of it there is, or two
numbers for the left and the right.

Programs for face capture look for names such as `eyeBlink`, `jawOpen` and `noseSneer`. Those
are the ones of ARKit without `Left` and `Right`. The app lists them.

## Fat

`layer fat { amount = 0.4 }` sets how plump the whole creature is, from -1 for skin and
bones to 1. At 0, or without it, the flesh is as thick as `radius` says. Points stay where
they are. Plates and rods under the skin show more on a bony creature and sink into a plump
one, without a change to their `depth`. The viewport writes this too, and a slider can
drive it: `fat.amount -= starvation`.

A limb's own `fat` goes on top of that, as one number or a list spread along it like
`radius`: `fat = [0, 1.2, 0]` is a big belly.

`jiggle` in the same `layer` sets how loose the flesh is, from 0, which keeps still, to 1 for
a waterbed: `layer fat { jiggle = 0.3 }`. It hangs, ripples and slides over what is under it
while the creature moves. The file keeps the shape that it has at rest.

`tight` in the same `layer` pulls the skin in, from 0, which leaves it as it was shaped, to 1:
`layer fat { tight = 0.5 }`. Skin gets as small as it can until a bone or a muscle stops it.
What is sculpted lies on top of that.

No other kind of `layer` can be drawn yet.

## Plates and rods

The viewport writes these when one is drawn. A `plate` of the specification's kind,
without an `outline`, cannot be drawn yet.

1. `parent` is the place on a limb that it is seated on, such as
   `spine.points[0.44]`. It moves with the bone there.
2. `outline` holds the corners of a `plate` or the path of a `rod`, on the resting
   skin. They are offsets from the seat in the bone's own directions: sideways, along
   it, and out of its front.
3. `thickness` is half of how thick it is, in meters.
4. `depth` counts in thicknesses. At 1.5 it lies on top, at 0 its face is just under
   the skin, and at -3.5 it is out of sight.
5. `raw` is how torn the skin is where it breaks through, from 0 to 1.
6. `swell` is how much the skin around it inflates while it is under there, in
   thicknesses. Without it that is 0.
7. `stretch = 1` keeps the skin over it however far out it is, and then `depth` goes up to
   6. Without it that is 0, and the skin tears.
8. `loose` is how much it lags behind and swings when it is moved, from 0, which it is
   without this, to 1.
9. `sharp` lists the corners that are points, counted from 0, such as `[0, 3]`. The edge
   goes smoothly through the others.
10. `dome` is how much a plate bulges out in the middle, or a rod arches, from -1 to 1.
    Without it that is 0, and a plate curves like the skin it was drawn on.
11. `holes` says where each hole of a plate starts among the corners of the `outline`.
    With 14 corners, `[5, 10]` is a rim of 5 corners, a hole of 5 and a hole of 4. All
    need 3 or more.
12. `lift` raises one edge of a plate off the skin, so that it lies over the next one like
    a shingle. It points at that edge in the bone's own directions, like the corners do,
    and its length is how steep the plate stands. The edge across from it stays down.
13. `ride` lets it ride over the nearest joint of its bone, like a kneecap. At 0 it stays with
    the bone before the joint, at 1 it goes with the one after it, and at 0.5 it takes half of
    the turn. Below 0, or without it, it only turns as far as it reaches over the joint.
14. `sink` is how much deeper it sinks when that joint bends as far as a knee does, in
    thicknesses, from -3 to 3. Below 0 it comes out.

## Strings

A `string` makes a plate or rod move when something else does. The viewport writes these
too.

1. `to` is the plate that moves, or a list of them, such as `[rod1, rod2]`. `from` is
   what they listen to: a point of a limb, such as `arm.points[1]`, a beat, or another
   plate. Strings that would go in a circle are left out,
   with a notice.
2. `pull` is how much it moves. 1 is all the way, 0 not at all, and below that is the
   opposite. It stops at 1.5 either way.
3. `when`, `slide`, `turn`, `rise` and `swell` are what it was shown. When the other end
   does `when`, the plate slides over the skin by `slide`, in meters, turns by `turn`,
   comes out by `rise` and inflates the skin by `swell`, both in thicknesses. In between
   it goes part of the way. `when` and `turn` are axes as long as the angle, in degrees.
4. Without `when`, the plate goes along as if it were fixed to what it listens to, but
   not farther than about its own size. A beat pushes it out, or
   inflates the skin that it is under.
5. `ripple` is how much later each plate of the list hears a beat than the one before, in
   seconds.

A `beat` is a rhythm for strings to listen to. `every` is how long it takes to swell and
sink again, in seconds, and `nerves`, from 0 to 1, is how much it twitches. For a string
on a beat, the first number of `when` is how full the beat is, and not an angle.

What a string was shown is for plates on the right side of the body. On the left it is
mirrored.

## Two sides

A part whose name ends in `_left` belongs with the one of the same name that ends in
`_right`. While the viewport's mirror is on, it changes both together. Nothing else ties
them, so a file can make them as different as it likes. Left is the
creature's own left, as in other 3D tools: where x is higher, since it faces +z. Seen from
the front, that is on the right. A part in the middle needs no such name.
