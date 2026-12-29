# Bones and flesh apart

**File > Export bones and flesh apart** (`export --layers` without the window), writes two files on
the same skeleton, for flesh that an engine draws in its own way, like mist or slime:

- `creature_bones.fbx` has everything hard: solid limbs, plates, rods, eyeballs and teeth. They
  come out whole, also where they are deep in the flesh.
- `creature_flesh.fbx` is a closed shell. It also covers solid limbs that something else grows
  from, while claws and other solid tips stay bare. Its shape `tight` draws it onto the bones, so
  fading that in and out makes it cling and swell. A second UV channel, `Depth`, has the depth
  of the nearest bone in U and how far `tight` moves the skin in V, both in centimeters.

`export = NAME` on a limb, plate or head in the `.flesh` file puts that in a file of its own
instead, on the same skeleton.

Hard parts can leave in files of their own too, on the same skeleton. Select them, type a name
under *Export groups* in the panel, and they go together, such as `weapons`. Click a name
under *Show* there to hide a group while you work. It is exported all the same.

A **secondary** bone is not in the exported skeleton, in layers or not. Its flesh follows the
nearest bone further in that is. If it glides, like a shoulder blade, there are shapes such as
`blade_glide_on` that slide the skin along with it. What it did by itself, such as bending or
swinging loosely, is lost.

A hard secondary limb, such as a spine on a leg, is joined to the hard limb it grows from, so
that a game does not draw hundreds of pieces. Give it an `export` layer to keep it separate.

The shell is made for a volume shader, which is yours to write. A recipe for Unreal, as a starting
point and not a finished material: import both onto one skeleton with **Import Morph Targets** on,
and give the flesh a translucent material that marches from the surface into the shell. The
bones are opaque, so stop at the scene depth. Take the noise from **Pre-Skinned Local
Position**, moved along the view ray, and it sticks to the body when that moves. Unreal's own
Heterogeneous Volumes play back frames and do not follow a skeleton.
