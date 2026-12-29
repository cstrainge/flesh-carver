<img src="docs/icon.png" width="160" alt="A ball of red clay with a cleaver sunk in the top">

# Flesh Carver

An expressive creature design suite, for your dreams as much as your nightmares.

It is parametric flesh CAD: the armature is the rig, the surface is a signed distance
field, and no vertices exist until export.

![A clawed arm of oxblood clay with its bone-white armature showing](docs/clawed-arm.png)

## Run it

```sh
cargo run --release
```

On Linux it needs `libfontconfig-dev` and `libxkbcommon-x11-dev` to build.

**On a Mac, save your work in other programs before you open the window.** In two runs on
28 December 2026 it made the graphics card of a MacBook restart. That has been worked on since, but
nobody has tried it on a Mac again yet. Commands such as `flesh-carver export` don't use the
graphics card, so they are safe.

On a Mac, `./mac-app.sh` makes `Flesh Carver.app`, to drag into Applications and double-click.
[For other people's Macs](#a-mac-app-to-hand-out), it needs signing.

Pick **New creature** to get a torso to pull limbs out of, or start from a bare ball of clay. Nothing is
saved until you press **Save**. You can also open a creature from anywhere, or drop its
`.flesh` file on the window.

Pick a tool from the bar on the left, where tabs sort them by what they do, then drag on the creature.
A tab also hands you the tool you last took from it. The same tools work on every creature, and any part of it will do: you do not have to hit a joint. What
you can set about the tool and about the part that is selected is in the panel on the right,
and only that. *Hide settings* at the top folds it away, and *Settings* brings it back.

The bottom of the window says what the tool does and what each key changes. Hold a key and it
lights up, with what a drag would do now. Click a key there and it stays held until you click it
again. The button with the three dots, or `F1`, opens a card with steps and tricks for the tool.
The cards are the files in [crates/flesh-viewport/help](crates/flesh-viewport/help). *Show hints* in the *View* menu turns
the text off.

- **Select** picks up anything: a plate, rib, muscle, joint, eye, mouth, or the skin of a fin.
  A click on bare flesh picks its limb, and *Muscle* swells or slims all of that bone. The
  gizmo then has the whole limb, be it a leg or a finger: drag its flesh or its arrows to
  slide the limb over the body, the round dot to swing it, the ring to turn which way it
  faces, and the square to size it. *Length* and *Thickness* do only that. So any finger
  makes a thumb, and a hand has as many of them as you like. A click on a joint has only that joint.
  Drag the skin of a fin or a palm to pull its edge further out or back in. Its sliders set how
  far it goes, how scalloped and how thick it is. In a fan that you just made, click it twice.
  `Delete` removes what is picked. No tool makes a muscle, plate or limb from a click: that takes
  a drag. Drag a plate and it slides over
  the body, around the back or onto another limb. For exact moves it has a gizmo: the
  green arrow goes along the limb, the blue one goes around it, and both follow the skin.
  The yellow arrow pulls it out or pushes it in, the ring turns it and the square sizes
  it. The dots are its corners. Drag one to reshape it, drag a small one between them to
  add a corner, and drop one on the next to remove it. Double-click one for a
  sharp point. Double-click the plate itself to punch a hole there. Drag inside the hole to
  move it, drag its dots to shape it, and `Delete` fills it in.
  Drop a dot on one across the plate to cut the plate in two between them. *Dome* puffs a plate up or hollows it out, and *Arch* bows a rib.
  A joint has arrows too, along its bone, sideways and out of its front, and the square
  makes it thicker.
  `Shift`-click to pick several parts, or drag a box around them with `Cmd` or `Ctrl`
  held. Then drag one and they all go: a row of plates, two whole fingers, or a joint and a
  muscle. A muscle that holds on to what moves comes along by itself.
  They get one gizmo together: an arrow moves all of them one way, up, sideways or to the
  front. The ring turns, the dot swings and the square sizes each limb and plate on its own
  place, so fingers stay on the hand. Picked joints turn around their middle.
  `Esc` during any drag puts everything back as it was.
  A click on bare flesh with `Shift` picks a whole limb. *Hide the rest*, or `O`, shows only
  what is picked, close up, so that nothing is in the way. *Show everything* or `O` brings it
  all back.
  With two plates picked, *Join* makes them one.
  *Row* repeats the plate, rib or small limb that is picked along the next line you drag:
  overlapping armor, ribs, spines, teeth. Go back to make the row shorter. Its dials then
  set how close they are and how big the last one is.
  *Split in two* cuts the limb of the picked joint in two along its length, from that joint
  on. A hand shares out its fingers, and muscles, plates and clay go with the half that they
  are on. Its dials then set how far apart the halves are and turn the cut. With *Mirror* on,
  a tail in the middle becomes a left and a right one.
  A part with nothing like it on the other side has a *Copy to other side* button, which
  takes along all that is on it.
- **Pose** moves a limb without stretching it. Drag the flesh, and that part swings from the
  joint where it starts: the palm bends the wrist, and the arm stays. Drag the ring of a
  joint, and the limb follows: pull the wrist, and the elbow and shoulder turn. *Drag* sets what a pull does.
  *Draws* lays a whole limb along the line you draw: press where the bend should start. Zigzag
  across a leg and it winds around it, and a line that crosses itself coils. *Stretches*
  makes a neck or spine longer in this pose only. *Cracks* bends one joint past its limits,
  and *Heal* brings them back. *Pinned* keeps a joint where it is while you pull the rest:
  pin the feet and pull the hips down, and the creature crouches. *Play* shows the movement
  from rest to the pose and back, and *Relax* puts every limb at rest. Click a joint
  to set its *tone* or its *Floppiness*. A floppy limb trails behind the body
  and whips, like a tail or a tentacle.
  The orange dot bends the limb forward and back, the teal one bends it to the side, and the
  purple one twists it about itself. Point at one and it says so, with a faint hint of where
  the limb would go. A gray lock takes the place of a dot that cannot go anywhere.
  Grab a dot or any place on its curve, and keep dragging the way it goes there: the joint
  turns until its limit, even past the end of the curve, and dragging back undoes it. Joints
  that are locked show a faint red lock, which stands out when you point at one or pick it.
  To give a joint a limit, turn it as far as it should go and press *Stop bending here*, or
  the same for leaning and twisting. Then turn it the other way and do that again, because
  each side has its own limit: a wrist leans further away from the thumb. At a limit
  a lock shows up beside the dot, and the button lets the joint go further instead.
  *Set limits* shows how far the joint goes, and is the same for every joint. *Forward and
  back*, *Side to side* and *Twist* each have a *Lock*, a slider for either side, and dots of
  the same color to drag on the creature. A bend turns along with the twist, so a hand that is turned
  over still bends toward its palm. Switch *The bend turns with it* off for an elbow. The blue dot turns which way a joint bends. *Hinge* and
  *Ball* are good places to start from. Click another joint to go on with that one, and press
  *Done* or Esc to go back to posing. The limits stay on, and their dots are out of the way.
  *Copy to whole limb* is for spines, necks and tails. To make a solid hip or
  shoulder, pick its joints with Select (Shift-click) and press *Lock together*. In Pose they
  then move as one piece, and the limbs that start there still swing. Stretch can still
  change the shape of that piece. To
  make two hands grow into one lump, pick a joint of each arm and press *Tie ends together*.
  Wherever one goes, the other comes along, as far as the limits of both let it. Melt the
  flesh with Fuse. *Glide* lets a whole limb
  slide over the body it grows from, like a shoulder blade over the ribs. It stays as deep in
  the skin and leans with it, and the yellow line shows how far it goes. Pull its first joint
  to slide it, or pull further along and it comes with you. Limits hold in Pose and
  Play, are saved with the creature, and shape the bends in an export.
  *Animate* opens a timeline, 30 frames to a second. Click a frame and pose the creature
  there: that makes a key. In between it moves from key to key by itself, muscles, tendons,
  loose limbs and all. Drag a key to change when it happens, or hold Alt to leave a copy
  behind. A creature can have many *Moves*, and *Loop* makes one go round and round. What is
  pinned in two keys in a row stays put on the way, so a foot does not slip, and neither does
  one that stands on the floor in the same place in both. *Weight* weighs the bone, muscle and
  fat of the creature and shows where all of that sits. Where the feet cannot carry it, or it
  hangs in the air, a ghost shows where the body would have to go. *Take it* puts the keys
  there, and nothing else ever moves them. The pose that the
  creature has outside of the timeline stays as it is. Jaws, eyes and expressions have small
  keys of their own, so the head goes on turning through a wink. *Blink* shuts all eyes at the
  frame you are on and opens them again right after. The sample arm comes with one, *fist*.
  Pull a lower jaw to open it, an eyelid to shut it, or an eyeball to make it look around.
  *Look at me* turns all eyes to you. In Play eyes blink, and a creature
  that has no pose bites.
  *New expression* teaches the creature something to do, such as a snarl. Pick a name, drag the
  face to where the snarl takes it, and press *Done*. From then on a slider plays it. Jaws,
  lids, eyes and limbs move as always. Drag a lip, a brow or a cheek and the skin comes along,
  with a dot where you hold it. Scroll while you drag to take more skin along, and press Delete
  to let it go. *Pulls skin* does that anywhere on the body. The names in the list are the ones that
  face capture knows.
- **Stretch** reshapes the body. Bones grow and shrink, and the limb beyond the joint
  comes along, unless you turn that off. Click a joint to set its thickness.
  Pull a knuckle and the palm changes shape with it: the bones beside it give a little, and
  the flesh between them fills the gap. Hold Ctrl or Cmd to move only that one point.
  The limb of a selected joint has a small dot halfway along each bone. Click or drag one
  for another joint there.
- **Solid** turns flesh hard, with Select, Stretch or Grow. Click a joint and pull up
  *Solid*, and the limb is solid from there to its tip. That brings more dials: how sharp
  and full it is, how far it hooks and which way, how wide and hollow, how far the skin
  climbs over it, its color and shine. A claw, horn, spike or blade is a mix of those, and so is
  anything you come up with. At 0 it is flesh again.
- **Secondary bone** keeps a limb out of the exported skeleton. Click one of its joints with
  Select, Stretch or Grow and tick it. The limb still holds muscles, shapes the flesh and
  moves, and its bones show as blue dashes. What grows from it stays primary.
- **Shape** makes a body wide, flat, deep or narrow. Pull the side of a chest and it gets
  broader; turn the view and pull its front and it gets deeper. Push to go the other way.
  Only the place you pull changes, so the waist can stay narrow, and arms and legs keep
  their place on the skin. Pick *One side* to pull only the skin near the pointer out of
  any limb, or push it in: the ball of a thumb, a calf, a brow or a snout. *Reach* sets how
  much comes along. Where limbs run into each other, select one first and the pull goes to
  that one. Heads always work this way. Skin that faces you comes out with a pull up.
  On a head, pull the tip of the nose or the back of the skull to make it longer. A skull
  can be pulled straight out of a neck that is thicker than it.
- **Grow** pulls out new limbs. Hold `Ctrl` (`Cmd` on a Mac) and drag out of the body, or
  from the end of a limb to add to it. Press `Space` on the way to leave a joint there and
  keep pulling. Without the key, a drag moves the joint it starts on. Pick *Drawn* and the
  limb grows along the line you draw: a curled horn, a tentacle, a vine. Zigzag across a leg
  and it winds around it. Scroll on the way for a thicker or thinner one. *Strands* twists
  several into a rope, *Coil* winds it like a spring, and *Tip* is how pointed it ends.
  Long ones wind more loosely.
- **Pieces** pulls out a whole hand, claw, fin or head in one drag. Hold `Ctrl` (`Cmd` on a
  Mac) for that, and for a new eye or mouth. Without it, a drag only changes what is there.
  Pieces are ordinary
  `.flesh` files in the folder `pieces`, and the program has a copy of them inside for when
  that folder is missing. To add your own, select a limb and click *Keep as
  piece*: it goes to `Documents/FleshCarver/Pieces` with all that is on it, sculpting
  and scars too, and every creature can use it. Only paint on masks stays behind.
  Pull a claw out of one toe, select it and click *Copy to the rest*, and every toe gets one.
  What you sculpted into it goes along, and stays on when you change the claw later.
  Change it and click again, and they all follow.
  Hands, paws, hoofs, fins and wings are a kind that can be tuned. They are all
  bones side by side with skin between them, so a fin is as quick as a hand. Pull it from
  the end of an arm, or anywhere on the body. Scroll while you pull for more or fewer bones.
  Then pull a finger aside, or pull the skin out toward the tips. The
  sliders change the last one, or the one you click. Wings and fins lie on the skin where you
  grab it. After that its bones are limbs like any
  others.
  *Head* pulls a plain head out of a neck, with its nose at the pointer. It is one skin that
  the Shape tool can pull into anything. Pull the snout to aim it.
  *Eye* opens an eye anywhere on the skin with a click. Drag its middle to move it, or its
  edge to shape the opening. Seen from the side, that pulls the lid out from the face or
  sinks it in. Scroll while you drag for a bigger one. The sliders on the right set
  how wide it is, how angry, and where it looks. With the mirror on you get two, or one in
  the middle of a face. It takes from no lids to eight, coming from any side: two make an
  eye, one a gill, and five shut like a purse. Turn *Ball* off for an empty
  socket, *Round* behind its lids like a real one or *Straight* like a hole.
  *Mouth* cuts a mouth into a head, or into the end of any limb, where you click. Drag a jaw
  to open it. Drag where the lips meet to bend them, and drag a tooth to make it longer or
  shorter. The sliders set how wide the mouth is, where its jaw hangs, how far the upper
  teeth hang over the lip, the tongue, and all the teeth at once. Pose moves the jaw and the eyelids
  too, and clay on the jaw comes along.
- **Prefabs.** *Keep as prefab* in the search (`Ctrl+K`) keeps a whole creature in
  `Documents/FleshCarver/Bodies`, to start others from. A folder called `bodies` next to the
  program works the same way.
- **Muscle** strings muscles between any two places. Hold Ctrl (Cmd on a Mac) and drag from one
  place to the other to make one. Without the key a drag never makes anything: it selects and
  changes what is there. Drag its flesh or its arrows to move all of it. Drag its dots to
  move the ends, and the one in its middle to slide the bulge along it. That never bends it:
  drag its diamond to steer it around things, and back to make it straight again. Drag the
  square beside the bulge to make it thicker there, and the bar past it to make all of
  it wider and no thicker. They all stay on the skin that
  they are on, and never jump to what is behind it or next to it. Press Ctrl (Cmd on a Mac)
  during a drag to put them on whatever is under the pointer. With the key held, small dots
  show where a drag makes another bulge, and small diamonds where one makes another bend. A
  bulge that is dragged into the next melts into it. *Swell* makes the whole flesh of a limb thicker or thinner instead.
  The dot on such a limb slides its fat part along the bone, and a drag on its flesh sets how
  fat it is.
  *Fan*, *Sheet* and *Row* make several at once wherever you drag, on any body: a fan from its
  wide end to where the muscles come together, a sheet along its fibers, and a row across
  the way you drag. The sliders set how many there are, how wide they lie at the start and
  the end, into how many blocks they are cut, and which layer they are on. New ones lie on
  top of what they cross. *Soft* goes from cords with grooves around them to mere form
  under the skin. *Tendon* makes one a cord that stands out when its joints bend toward it,
  such as those on the back of a hand, and fades when they bend away. If one came out wrong,
  drag its dots, or press *Quarter turn* or *Swap ends* to make it run another way. The
  *Muscles* slider turns one into several, or several into one. The arrows, the ring and the
  square on it slide, turn and size them all, here and with Select. Click one again to have it alone, Shift-click to add more, or drag a box
  from beside the creature with Ctrl or Cmd held.
- **Fat** makes the whole creature bonier or plumper. Drag its skin outward or inward, or
  use the slider. Bony limbs get knobby and show their muscles and ribs. Plump ones bury
  them and crease at the joints. Pick *Just here* to fatten only the place you drag, for a
  big belly on skinny legs. *Jiggle* sets how loose the flesh is, from firm meat to a
  waterbed. It hangs, ripples and slides over the bones while you pose or play.
  *Squish* is how much it gives way where it meets the ground: feet go flat and spread, and
  the bone stops it. Drag a foot down onto the ground with *Pose* to see it.
  *Skin* pulls the skin tight until bones and muscles stop it, for something gaunt.
  *Guts* puts soft insides in, for a belly, a throat or a hump: click the creature, drag
  them where they belong and set how full they are. Empty ones let tight skin cave in.
  *Paint on* puts fat only where you brush it: *Firm* padding, *Soft* rolls, *Hanging* flesh,
  *Lumpy* or *Full of air*. Hold Alt to wipe. Set how thick and loose each one is, how far it
  hangs and how lumpy it gets, and use as many kinds on one creature as you like.
- **Skin** dresses the creature. Pick *Pebbles*, *Tiles*, *Shingles*, *Studs*, *Cobbles* or
  *Bark*, and it lies on all of the skin, bends with it and closes up in every crease. Click
  a limb first to dress only that one. The back, the sides and the belly can each look
  different, and the dials take it from fish scales to armor or tree bark. Spots and their
  colors come with it, and *Speckle* breaks them up into fine specks. Pick *Where I paint*
  to brush it on in patches: scales get smaller, flatter and rarer toward the edge of a
  patch until only skin is left. `Alt` takes them off again. *Missing* leaves single ones
  out anywhere.
- **Plate** puts something hard in the body. Hold `Ctrl` or `Cmd`, draw a shape and it
  fills in with bone; the end joins the start by itself. Pick *Rib* to draw along a line instead. Then let
  go of the key and drag it down, and it goes under the skin, which closes over it. Drag it up
  again and the skin stretches over it like a tent, or pick *Tears* and it breaks out. *Swollen skin* sets how much the skin
  inflates around it. The dots on its edge reshape it here too. A plate drawn on
  a joint rides it like a kneecap: it stays in front of the joint however far that bends.
  *Goes with the joint* sets which bone it follows more, *Sinks in the bend* lets it
  settle in or push out, and *Rides the joint* switches it off.
- **String** makes a plate move when something else does. Hold `Ctrl` or `Cmd` and drag
  from a joint to a plate, or
  from one plate to another that it should go along with. Slide the bead for how much;
  past the middle the plate does the opposite. To show it what you want, pose the
  creature and drag the plate to where it belongs, or turn it by its rim. It works out
  the way there and beyond. A plate can hang on as many strings as you like.
  With the key, drag from a heart at the top and across a row of ribs, and they all breathe, one after
  the other. A click on the heart holds the breath, to show a rib where it belongs when
  full; the rest copy it, mirrored on the other side. *Play* sets everything going.
  *Nerves* makes it twitch.
  Ribs under the skin inflate it as they breathe. *Floppiness* makes them
  lag behind the body, swing and settle, when it plays and when you pose it.
- **Scar** leaves an old scar where you drag. It knows which way the limb runs: a cut
  across it healed wide and puckered, one along it thin. Hold Alt for a fresh gash. On a
  bare plate it carves a gouge, which rides the plate.
- **Veins** grows a whole network of them with one button. They run along the limbs, branch
  and get thinner on the way, and stay off claws and plates. *Grow others* gives another
  pattern, and the same *Pattern* number always grows the same veins on the same body. *How
  many*, *Thickness* and *Height* change those that are there, and below zero they are cracks.
  Click bare skin to grow them on that limb only. Every vein is a stroke of its own: click one
  to change it, drag to bend it, and Delete takes it off with all that branch off it. Hold Ctrl
  (Cmd on a Mac) and drag to draw one. In the view they are bumps. Exports color them too, by the
  mask `veins`, whose look you can change with the Mask tool.
- **Anatomy**, at the top of the panel, says how deep you work. *Bones* takes the flesh off, so
  that you can sculpt the hard bones inside like anything else, and Pose, Select and Stretch
  go on working. Every bone is a plain pole until you do something to it. Select a joint for
  *Bone thickness*, *Bone width* (wide and flat like a shoulder blade) and *Segments*, which
  divides a bone evenly, like a spine. With *Stretch* you drag
  one segment longer or shorter, and the ones around it give way. Turn on *All segments at
  once* in Sculpt and what you do to one vertebra lands on every other, as big as each of
  them is. Turn it off to rough up a single one. The flesh comes back with *All*. What you sculpt
  on a bone lifts the thin flesh over it a little, and a bone that gets to the skin pushes it
  out. Pull the skin tight (*Skin* in the Fat tool) and knuckles and ribs stand out clearly. That
  shows a moment after you come back up. Changing the number of segments hides what was
  sculpted on them until you set it back.
- **Sculpt** works the skin like clay. *Clay* builds it up, *Inflate*
  swells it straight out, *Flatten* planes off what stands out, *Crease* cuts a sharp fold,
  *Pinch* draws the skin together to sharpen folds and rims, *Trim* slices off what is past a
  line you draw across it (*Alt* takes the other side), and *Smooth* irons out lumps and
  creases, in the body too. Four brushes take hold of a lump, and then you drag: *Move*
  pulls it along. *Tug* does too, but the flesh keeps its volume, so it gets thin or bulges,
  and it slides over the bones. *Twist* turns it like a knob. *Swell* blows all of it up, and
  *Shrink* does the opposite. *Folds* wrinkles the skin
  and knows the body: the wrinkles run across the limb, crowd at the joints and part
  around a plate under the skin, like a kneecap. *Bone* brings out the skeleton where you
  rub: joints knob out of a hollow, shafts show as a ridge, and so does a plate under the
  skin. Alt buries them again. *Edge* finds the rim next to the
  pointer and sharpens it into a blade; Alt cuts it flat. Most brushes have an opposite next
  to them, such as Inflate and Deflate. Hold Alt for the opposite of the one in hand, and
  Shift to smooth. With a pen, press harder to go deeper, and with *Pen changes size* wider too (so far on Windows, and on a Mac). The ring shows the size, and has the color of what the brush will do. What you sculpt
  rides on the flesh, so it bends, bulges and stretches with the body. Bare plates take
  clay too, all but folds and bones. A stroke stays on the plate or the skin where it began.
  Brushes work around thin spines, unless you start on one or stroke along it.
  Fingers, toes, spines or whole legs can be sculpted all at once: pick one with Select and
  press *Link all*, or pick several and press *Link these*. A stroke on one lands on all, at
  the size of each, until you press *Release*. Then each is on its own again.
  Nothing you sculpt is final: pick *Old strokes* on the right and click any stroke, however
  old, to drag it elsewhere, give it another brush, size or strength, or delete it. What you
  sculpted over it later stays and adapts.
- **Hair** pulls locks of hair out of the skin: manes, beards, tendrils, whiskers. Hold Ctrl,
  or Cmd on a Mac, and drag out of the skin, and the lock goes where you go. It lies on the body where it meets it and
  hangs free where it does not. Hold Shift, or pick *Comb* on the right, and drag over hair
  to lay it the way your hand goes. Click a lock to pick it. Then drag its first dot to move it
  over the skin and the others to bend it, and set how thick, full and long it is on the
  right. With no fill at all it is a single hair. Pick *Paint* to grow a whole patch, or a whole
  head: drag over the skin and hair grows there, lying the way you drag and thinner toward the
  edge. It leaves claws, plates, scales and scars bare, unless you start on one. Hold Alt to
  take hair off. Pick *Style* for waves, curls, clumps, frizz, flyaways and the colors at the
  roots and the tips: set them and drag over hair to give it that look, or style all of it at
  once. Hair goes along when you pose or reshape the body and stays out of its way. It does not swing yet, and exports leave it out.
  Pick *Feathers*, hold the same key and drag out of a limb to pull a whole row of feathers along it, as long as you
  drag. Then drag the dots on the first and the last one: the others fan out between them, and
  open and shut like a wing when you pose the limb. *Zipped* goes from a closed blade to loose
  barbs. Exports leave feathers out too.
- **Mask** marks places for other programs: where mist leaks out, what glows, what is wet.
  What a mask means is up to you. Make as many as you like, name them, and paint each one on
  the creature with a soft brush. Hold Alt to wipe. A mask changes nothing about the shape,
  and its paint stays where it is when you pose or reshape the body. Export makes a gray
  texture of every mask, except those where you turn *Export* off. Eyes and teeth take no
  paint.
  *Brush* has more than a soft one: *Splatter*, *Dry brush*, *Scratches*, *Cracks*, *Stitches* and
  others. Each is a *Stamp* that touches down again and again along the stroke, and the sliders
  below it say how hard its edge is, how far apart the stamps are and how much they differ.
  Under *Skin there*, *Own look* gives what you paint a color, shine and pores of its own:
  old scars, stains, wet spots, gold leaf. A moment after each stroke the view shows it too, all but
  the pores, which are in the exported textures. Scars from the Scar tool look like scars by
  themselves.
  *It changes* turns its color or its shine off, so that one layer can change just the other.
  *Height* makes it stand out like a crust or sink in like a rash, and *Light through* lets more
  light into the flesh, as in a blister, or less, as under dried mud. Both show in the exported
  textures and not in the view yet.
  Such a look can also go places by itself. Pick a *Material* such as *Grime* or *Gilded*, and it
  settles in the folds or on the edges, over bone, on thin skin, over muscle or on top, as much as
  its sliders say. *Seams* are where plates and claws meet the skin. *On the one below* and
  *Around the one below* follow the layer below in the list, even a hidden one: a dry rim around
  each stain, say. *Fold size*, *Contrast*, *Patch
  size* and *Shuffle* change how it spreads there. Paint where you want more of it, and wipe it off
  where you want none.
  *Wears off* eats into the surface instead, down to the layers inside that are described below.
  *Scuffed* does that to all edges.
  Masks with a look stack like paint. The one at the top of the list covers those below, and *Move
  up* and *Move down* change that. *How much shows* makes one fainter, *Mixes as* tints,
  darkens or lightens what is below instead of covering it, as in other painting programs, *Only on
  the one below* keeps it to where the layer below it is, *Hide* leaves its look out,
  and *Lock* keeps brushes off it.
  *+ Layer inside* says what the creature is made of below its surface: any number of layers, each
  with a name, a thickness and a look. They show where you dig with *Cut open* on in the Sculpt
  tool, the next one the deeper you go. A layer can also have the shape of the creature's bones or
  muscles, so that a cut lays bare the very ones that are there. Any other groove or dent keeps
  the skin it had. How a cut looks is up to the brush: *Ragged*, *Wet* and *Burnt* below *Cut open*
  go from a clean slice to shreds, blood and char, and each stroke keeps its own.
  *Solid clay* is a mask with a job: what you paint with it keeps its shape when the creature
  moves. Each patch slides along with the flesh as one piece, like a scale on a crocodile's
  back, and the skin between the patches does the stretching. Leave gaps where it should bend.
- **Web** pulls skin out of a line. Hold Ctrl (Cmd on a Mac) and draw a line on the skin, then
  drag the line. Let go on another limb and the web hangs between the two, like a bat's wing.
  Let go in the open for a fin or crest. A line that dips from one limb into the
  next, such as from the thumb to the first finger, fills the gap between them. Scroll while
  you pull for anything from bat skin to a meaty fold. Click a web later to tune it, or drag it
  to pull its edge.
- **Cut** chops off a limb, takes out a plate or string or wipes off a scar. It cuts a lock of
  hair right where you click, like scissors. What would go is
  crossed out before you click.
- **Duplicate** saves you from doing the same limb six times. Click the limb that is done, then
  Shift-click the others, or press *Do all others like it*. They get its claws, plates, muscles and
  sculpting, each at its own size, and keep their own length, thickness and pose. With the mirror
  on, the limbs across get it too. One undo takes all of it back. Then change each one as you like.
  A claw goes onto the claw of the finger that you click, and never turns the finger hard.
  Do it again later and they get what is new on the first one, while your changes to each limb
  stay. For that there are two edit layers: *Copied limbs* has what came across, and *Own touches*
  above it has what you did to those limbs since. Hide either one to see what it does. Turn on
  *Start over from the first* before a click to throw the own touches of that limb away.
  With an edit layer of your own in hand, the sculpting goes on that one instead.
- **Fuse** melts two parts together on purpose. Flesh that is not connected only touches:
  thighs press flat against each other, with a crease between them. With this tool in hand
  there is a mark wherever two parts touch. Click it and they run into one, click again and
  they come apart.

![A hand, a paw, a fin on a back and a pair of wings, each pulled out in one drag](docs/fans.png)

![Thighs and an arm that press against the body with a crease, and the same melted together with Fuse](docs/fuse.png)

![A plate pulled into a jagged shape by the dots on its edge, with the gizmo around it](docs/select.png)

![A round tube of a body, the torso that a new creature starts from, and the same one with a broader chest and a narrow waist, each from the front, the side and at an angle](docs/torso.png)

The ball in the corner shows which way you look. Up always stays up. While the view turns, a
dashed line shows the axis, and the dot on it is the point that stays put: the spot you
pressed on, or else what is selected, or else the middle of what you see. The grid under the
creature shows level, and is gone when you look from below.

![The view turning around a hand, with the axis standing in it and the ball in the corner](docs/turning.png)

*Mirror*, under the tools, does everything on both sides at once: grow one arm and get
two, draw one rib and get a pair. New creatures start with it on. What comes out of the
middle, like a neck, stays there and stays single. Turn it off to change one side alone.
The sides keep their differences when you turn it on again.

![A creature that was only worked on from one side: its arms, horns, legs, muscles, scars and ribs are all in pairs](docs/mirror.png)

![A ball of clay, then with a neck and arms pulled out of it, then a long-armed creature with antlers and fingers](docs/growing.png)

A strung muscle bunches up when its ends come closer and pulls thin when they part, and
goes around a joint, not through it. *Tone* sets how hard it bunches.

![A thin muscle strung from the shoulder to the forearm, beefed up into a biceps, and bunched up in the bent arm](docs/strung.png)

Muscles follow either way. Stretch to a new elbow and the middle of the biceps comes
along partway. Close the elbow and it slides up the arm and bunches while the triceps
behind it pulls long; open it and they trade places. The more a joint folds, the more
its flesh creases instead of melting together. Folded past a right angle, any joint
squeezes its flesh out in rolls on both sides of the crease.

![Three creatures, each from skin and bones to super plump](docs/fat.png)

![A plain limb bending further and further, until its flesh bulges out of the crease](docs/folding.png)

*Creases* wrinkles the skin where a joint bends it: short lines that crowd over a knuckle,
and deep ones underneath that come around the sides. With a whole limb picked it sets all of
its joints. They cost nothing while you pose, and what you sculpt goes on top.

*Tone* sets how firm a joint is. Soft flesh squashes into bigger rolls. Past the middle of
the slider it squashes less and less and stops the bend, sooner on a thick limb than on a
skinny one.

![The same bend with soft, ordinary, firm and dense flesh, which stops it sooner and sooner](docs/tone.png)

![The arm at rest, with its elbow stretched down, opened, and closed with a bulging biceps](docs/muscle.png)

![A gouged shoulder blade standing out of the arm, half buried in torn skin, and under it](docs/plates.png)

![A blade under the skin on a string to the elbow: at rest, gliding along with the raised arm, and where it was dragged to](docs/strings.png)

![Four ribs under the skin on a string to a heart, and the skin swelling over them as they breathe in](docs/breathing.png)

![An arm with strands of muscle, creases and two spikes sculpted on it, and the same arm with its hand bent up](docs/sculpt.png)

![Wrinkles at the elbow, the wrist and a finger, and how they bunch up as the wrist bends](docs/folds.png)

![Scars across and along an arm, two that cross, and fresh gashes at the wrist and the hand](docs/wounds.png)

With a pen, give the held keys to its side buttons and to those on the tablet, as *Keystroke* in
Wacom's settings.

Can't find something? Click the box at the top, or press Ctrl+K (Cmd+K on a Mac), and type
what you want to do in your own words. It has every tool, brush, setting and command with
its shortcut, and knows other words for them, such as "horn" or "symmetry". What cannot be
done yet says what to click first.

Everything has a button. These are quicker:

| Input | Does |
| --- | --- |
| Drag beside the creature, or Alt-drag | Turn the view. Sideways goes around, up and down tilts, aslant does both |
| Right-drag on the creature | Turn the view around that spot |
| Shift, while turning | Stop at every 15 degrees |
| Drag the ball in the corner | Turn freely. The bars at its rim turn one way only |
| Click `F`, `B`, `L`, `R`, `T` or `U` on the ball | Look from the front, back, left, right, top or under. Again for the opposite side |
| `,` | Back to the view before |
| `G` | Show or hide the ground. It stays where it is while the creature moves. The *Ground* settings raise, lower and tilt it |
| `L` | Park the light where it is, to turn the creature under it. Again and it follows your view |
| Ctrl+L or Cmd+L held, and move the mouse | Swing the light around the creature. It stays parked there |
| Shift-drag or middle-drag | Slide it |
| `V` held, and drag | Slide it, also on the creature |
| `Z` held, and drag up or down | Zoom |
| `V` and `Z` held, and drag | Turn the view, also on the creature |
| `C` held, and move or drag | Sideways for the size of the brush, up and down for its strength |
| Scroll or pinch | Zoom toward the pointer, or while pulling a joint, change its thickness |
| `1` to `9`, `0` | Pick a tool |
| `H`, `X`, `F`, `S`, `D`, `K`, `A`, `W`, `E`, `J` | Pick Hand and head, Cut, Fuse, Sculpt, Skin, Mask, Hair, Web, Duplicate or Veins |
| Scroll, or `[` and `]`, while pulling out a hand or fin | Fewer or more bones |
| Ctrl or Cmd and scroll | Wider or narrower brush. With Shift too, stronger or weaker. The ring fills up from its edge with the strength |
| `[` and `]` | Thinner or thicker, for the selected joint, the next scar, the lock of hair or the brush |
| `Page Down`, `Page Up` | Go one deeper into the body, or one out: hair, skin, flesh, bones, rig |
| `Space` while growing | Leave a joint and keep pulling |
| `Delete` or `Backspace` | With Select, take off what is picked. If nothing is, and with any other tool, take off the joint, plate, muscle, string, scar or lock of hair under the pointer. A limb closes up around a joint that goes |
| Ctrl or Cmd and drag, with Muscle, Plate, Grow, String or Web | Make a new one. Without the key a drag only changes what is there |
| Ctrl or Cmd during a drag of a muscle | Put it on whatever is under the pointer, also on another limb |
| Ctrl or Cmd while stretching | Move only this one point, or the rest of the limb too if you turned that off |
| `M` | Turn mirroring on or off |
| `P` | Play or stop |
| `N` | Open or close the timeline |
| `I` | Set a key at this frame |
| `.` | Next key |
| `B`, `R` | Hide the bones (they still light up under the pointer), show the whole creature |
| `O` | Show only the picked limbs, or everything again |
| Click beside the creature | Let go of everything that is selected |
| Ctrl+Z or Cmd+Z | Undo the last change, or with Shift, redo it |
| Ctrl+S or Cmd+S | Save, or with Shift, save under another name |
| Ctrl or Cmd with `N`, `O`, `Q` | New creature, open one, quit |
| Ctrl+K or Cmd+K, or Ctrl or Cmd with Shift and `P` | Find any tool or command and run it |

Nothing goes to disk until you save. The top bar says when there is something to save,
and you are asked before you close a creature that has unsaved changes. The first time you
save a new one, you pick its name and folder. The `FleshCarver` folder in your documents
is suggested.

There is one exception. While you have unsaved changes, a hidden copy of them stays in a
folder of the app's own, away from your files. If FleshCarver crashes, it offers to bring
them back the next time it starts. Saving or quitting throws the copy away.

A creature is one `.flesh` file. The shape comes first, and the scars, the sculpting, the
masks, the hair and the pose are in a `carving` block at the end. Creatures from before that have a
`.carve` file next to them. They open as always, and the next time you save they become one
file. The `.carve` file stays where it is until you delete it.

You can edit the file by hand. Saving keeps your comments, your order and your spacing, and
new lines are indented like the rest of the file. A line in the `carving` block that makes no
sense does nothing, stays where it is, and the app tells you which one it is.

The creature follows its file while it is open. Save the text in your editor and the creature
changes within a second, in one step to undo. If you have unsaved changes in the app, it asks
which of the two to keep. A file with a mistake in it changes nothing: the creature stays as it
was, and the app names the line.

Undo still works after saving, and goes
back to how the creature was when you opened it. To get rid of an older scar, use Cut.

The sample arm that the app starts with is a creature like any other. It comes from
`samples/arm.flesh`, and saving makes a copy of your own.

### Edit layers

Press *+ New edit layer* on the right and do whatever you like, with any tool. All of it goes on
that edit layer: what you reshape, sculpt, scar and paint, and new parts such as horns. *Hide* takes it all away, *Show* brings it
back, and *How much shows* sets its strength. Click another edit layer to work on that, or
*Plain creature* for what lies under all of them. You can come back to any of them whenever you
want. *Lock* keeps one from changing. The *...* next to that renames, duplicates or
deletes it, merges it into the one below, or makes a slider of it.

What is hidden is not exported either. Smooth and Move only work on the clay of the edit layer
that you are on. A new part hides with its edit layer, together with everything that sits on it.
What you did to that part elsewhere comes back with it. A part is there or not, so *How much
shows* does nothing to it. More joints in a limb that is already there, new colors and parts that
you take off can't be on an edit layer yet. They go on the plain creature, and the app tells you
when that happens. Poses don't belong to any of them.

### Sliders of its own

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

![The stalker's spine well fed, as written, and starved](docs/stalker-spine.png)

To render an image without a window:

```sh
cargo run --release -- --shot arm.png --yaw 200
cargo run --release -- --shot fist.png --move fist   # one image per frame
```

The light in an image stays in front of the creature. With `--follow-light` it goes along with
the camera, as it does in the window.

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


## A Mac app to hand out

`./mac-app.sh` makes an app that is fine on your own Mac. Others only trust it with a signature
from someone Apple knows, and after Apple has looked it over. You set that up once:

1. Join the [Apple Developer Program](https://developer.apple.com/programs/).
2. Make a **Developer ID Application** certificate, in Xcode under *Settings*, *Accounts*,
   *Manage Certificates*. This shows its full name:

   ```sh
   security find-identity -v -p codesigning
   ```

3. Make an [app-specific password](https://support.apple.com/102654), and save it in your
   keychain as `notary`. It asks for the password, so that it does not end up in your shell's
   history:

   ```sh
   xcrun notarytool store-credentials notary --apple-id YOU@EXAMPLE.COM --team-id TEAMID
   ```

From then on this signs the app, has Apple check it, and also makes `target/flesh-carver-VERSION.zip`
to hand out:

```sh
SIGN_AS="Developer ID Application: YOUR NAME (TEAMID)" NOTARY_PROFILE=notary ./mac-app.sh
```

Neither the certificate nor the password belongs in this repository. For another program, change
the names at the top of the script.

The [commands for a build](#use-it-in-a-build) work from inside the app as well:

```sh
alias flesh-carver='"/Applications/Flesh Carver.app/Contents/MacOS/flesh-carver"'
```

## Take it to Blender or a game engine

**File > Export whole creature** writes the creature at rest as an `.fbx`: quads that loop around every limb, the
skeleton with its weights, and two lighter versions for when it is far away. All versions
share their loops. Faces, hands and other fine shape get smaller quads than the rest, up to a
hundred thousand or so on a whole person, which takes a few minutes. The lighter ones are hidden when you open the file in Blender. An `.obj`
has the quads alone. [Without the window](#use-it-in-a-build), it is `flesh-carver export`.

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
| `skin_height` | how far scales, and looks with a *Height*, stand out, to push the surface out with. If a look sinks in, plain skin is gray and not black |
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

How it works is in [`crates/flesh-mesh`](crates/flesh-mesh/src/lib.rs).

### Into Unreal

Pick **File > Send to Unreal**. The first time it asks for your project's `.uproject` file, and
after that it's one click. **Send to another Unreal project** changes which one it is. **Send to new Unreal project** asks for
a name, makes a project with a floor and a sky, and opens it with the creature inside. It uses the
newest Unreal on your computer, and asks once where that is if it can't find any. Without the window:

```sh
flesh-carver export imp.flesh --send-to path/to/MyGame
```

The creature shows up in the open level, on the ground where the camera looks, with its materials on
and its first move playing. Nothing to click and nothing to set. It has worked in Unreal 5.9 on
Windows.

- The first time, this adds a small plugin to the project. Restart Unreal once after that, and again
  when it says that the plugin has changed.
- Everything is in `Content/FleshCarver/imp`. The level is not saved for you, except once in
  a project that Flesh Carver made.
- **Send it again** and the creature changes where it stands, with new and changed moves. A move
  that you deleted or renamed leaves its old clip behind.
- Notifies and curves that you add to a clip in Unreal stay. Edits to its bones or to the creature's
  own shapes are replaced the next time you send it.
- Give the materials another parent if you like, and that stays too.

To import by hand instead, there is **File > Export for Unreal** (`export --unreal`). It writes an
`.fbx` that you drop into the Content Browser with nothing to set. Color and normals are hooked up,
but an `.fbx` can't tell Unreal about roughness and light through the skin: put `skin_orm` and
`skin_subsurface` into the material yourself, or send the creature.

Either way:

- The creature is a single mesh with a material for its flesh, its bone, its eyes and its teeth,
  and with all its levels of detail.
- It stands on the floor, on a bone called `root` that you can move it by.
- Materials, textures and moves start with the creature's name.
- The clip that bends every joint is left out, and only your own moves come along.
- If the flesh jiggles, soft parts get bones of their own, with names that end in `_jiggle`.
  Your moves shift them as the flesh wobbles on the timeline. All other exports have them too.

[`tests/unreal`](tests/unreal/check_import.py) has a creature and a script that check an import.

An export of the whole creature goes into Unreal as well, but then turn on Flip Green Channel for
the normals.

![The clawed arm in Blender with its quads showing, at rest and with the elbow bent](docs/quads.png)

### Record what annoys you

Press *Record* at the top, or Ctrl+Shift+R (Cmd+Shift+R on a Mac), and work as you always
do. When something sucks, press `T`. That marks the moment, and a second `T` right after it
lets you type why. Without a recording, `T` starts one. *Stop* shows you the file, which is in
`FleshCarver/Recordings` in your documents.

The file has a copy of your creature, everything you did with its time, how long each step took,
and a small picture for every mark. It has no sound, and it stays on your computer until
you send it to someone. What they do with it:

```sh
flesh-carver replay trip.trip --out looked-at
```

That goes through all of it again without a window, and says what happened at each mark. For each one
it saves the creature as it was then, the picture from back then and a new one from today's program.
`--until 2` stops at the second mark, and `--no-drawing` needs no graphics card.

### Use it in a build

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

### Real size and units

Type a creature's **Height** under **Size**, such as `80 m`, `12 mm` or `6 ft 2 in`, and all of
it gets that large. You sculpt a kaiju exactly like a bug, because only its file knows the real
size. Sizes show in millimeters, or in meters for giants, unless you pick another unit.

Every export has the real size. An `.fbx` is in centimeters and says so, which Blender, Unreal,
Unity and Godot all read. An `.obj` cannot say what it is in, so it is in meters. For a tool that
wants another unit there is `flesh-carver export --unit mm`, and `flesh-carver set imp.flesh
--height 80m --out kaiju.flesh` sets the size without the window. We have measured this in
Blender only. A resin print is as long as you ask for, whatever the real size is.

### Bones and flesh apart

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

## Print it in resin

**File > Export for resin printing** saves one closed solid as an `.stl`, in the pose the creature is
in. Eyes, teeth, plates, sculpted detail and scars are all part of its real surface.

- Pick how long its longest side should be, solid or hollow, and how thick the walls are.
- A hollow one gets drain holes, placed low, behind or below, where they show least. Parts too
  small to drain are left solid.
- Thin bones and plates are thickened enough to print. It tells you if a part would come off
  loose.
- Supports are up to your slicer.

From the command line: `flesh-carver print imp.flesh --size 150 --hollow 2 --out imp.stl`.

## Crates

- `flesh-syntax`: reads `.flesh` files and saves edits back. `GRAMMAR.md` describes
  the format.
- `flesh-creature`: layers bases and traits, works out sliders, grows the result
  into an armature, and saves changes made by hand back to the file. It also reads and
  writes scars and poses; `src/carving.rs` describes the `carving` block.
- `flesh-kernel`: armatures, signed distance functions and scars, with no GPU dependency.
- `flesh-viewport`: what the app does, without its window: the tools, the commands and their
  shortcuts, and the sphere-tracing shader. New tools start in `src/tools.rs`, and
  `src/commands.rs` lists all that the search finds. `src/shaders/map.wgsl` explains the map
  that keeps rays from looking at every part. `src/trip.rs` describes recordings.
- `flesh-cli`: the commands for scripts and build processes.
- `flesh-carver`: the program itself, with its window and its panels, made with GPUI.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT), at your option.
