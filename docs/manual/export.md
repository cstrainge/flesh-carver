# Take it to Blender or a game engine

**File > Export whole creature** writes the creature at rest as an `.fbx`: quads that loop around every limb, the
skeleton with its weights, and two lighter versions for when it is far away. All versions
share their loops. Faces, hands and other fine shape get smaller quads than the rest, up to a
hundred thousand or so on a whole person, which takes a few minutes. The lighter ones are hidden when you open the file in Blender. An `.obj`
has the quads alone. [Without the window](command-line.md), it is `flesh-carver export`.

Plates that came through the skin, eyeballs and teeth are pieces of their own. The thin
skin of a fin or wing runs in straight rows from bone to bone. A head with a
mouth has loops along its lips and gets a jaw bone, an eyeball gets one to look around,
and so does every lid of an opening. Turn those of a jaw or of two lids around their x axis to bite and blink. For every
joint that folds there are two shapes, such as `elbow_bend` and `elbow_back`, which bunch up
its muscles and roll its flesh. Fade one in as far as the joint is bent. Plates over a joint
turn halfway, and the same shapes keep them stiff. A clip in the file bends one joint after
the other and does just that, then blinks, so press play in Blender to see it.

A hand that turns over wrings the whole forearm. For that, a long limb whose end can twist has
two more bones along it, such as `hand_twist1_left` halfway and `hand_twist2_left` at its end.
They do not turn by themselves: give the first half of the hand's twist and the second all of
it, or the skin pinches at the wrist. The clip shows it last. Engines have ready-made nodes for
this, and in Blender a Copy Rotation constraint does it.

Every expression becomes a blend shape that holds all it does: skin, jaw, lids, eyes and ears.
Those with a name that face capture knows are called just what it calls them, so a `noseSneer`
comes out as `noseSneerLeft` and `noseSneerRight`. Names of your own stay as they are, and what
a creature has no expression for is left out. Use either the shapes or the bones of a jaw or a
lid, because the two add up. In Unreal, turn on **Import Morph Targets**. Nanite ignores them.

Every move from the timeline is a clip of its own, under its own name, with bones and shapes
worked out for each of its 30 frames a second. Nothing has to be wired up to play one. Loose
limbs swing in it as they do on the timeline. Jiggle and loose plates are not in it yet.

All skin is laid out flat for textures, with seams where they show least, and all versions
share that layout. Next to the `.fbx` you get a folder of textures, and Blender shows the
color and the normals by itself. For the skin these are:

| File | What it shows |
| --- | --- |
| `skin_color` | the same skin as in the window, a little redder in folds, with its scars. To tint it over muscle or bone, use `skin_muscle` and `skin_bone` |
| `skin_normal` | everything finer than the quads, scars included; green points up (OpenGL) |
| `skin_orm` | shade in red, roughness in green, metal in blue, as game engines like it. Shade is only in here and not in the color |
| `skin_height` | how far scales, and looks with a **Height**, stand out, to push the surface out with. If a look sinks in, plain skin is gray and not black |
| `skin_id` | a color for each limb |
| `skin_subsurface` | how much light goes into the skin and comes out again nearby, white the most. Bone and muscle close below take some away, thin skin adds some. In Unreal it goes into Opacity of a material with the shading model Subsurface Profile, and in Substance Painter into the Scattering channel. Turn sRGB off for it |
| `skin_translucency` | the color of light that shines through from behind, worked out through flesh, muscle and bone: red in ears, fingers and webs, black where a body is thick |
| `skin_muscle`, `skin_bone`, `skin_scar`, `skin_thickness` | masks to paint with in Substance |
| `skin_mask_NAME`, `plate_mask_NAME` | your own masks: white where you painted, black elsewhere. They are plain amounts, so turn sRGB off for them in Unreal |

You pick the size when you export: 4K for most creatures, 8K for a hero that is seen up close,
and 2K or 1K for crowds and small devices. One set is enough for all levels of detail. Engines
make smaller copies of it (mipmaps) for creatures that are far away.

In Blender, turn off rendering (the camera icon) for the parts that end in `LOD1` and `LOD2`. Blender hides
them only in the viewport, and rendered on top of each other they leave dark blotches.

How it works is in [`crates/flesh-mesh`](../../crates/flesh-mesh/src/lib.rs).

![The clawed arm in Blender with its quads showing, at rest and with the elbow bent](../quads.png)
