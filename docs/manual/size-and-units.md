# Real size and units

Type a creature's **Height** under **Size**, such as `80 m`, `12 mm` or `6 ft 2 in`, and all of
it gets that large. You sculpt a kaiju exactly like a bug, because only its file knows the real
size. Sizes show in millimeters, or in meters for giants, unless you pick another unit.

Every export has the real size. An `.fbx` is in centimeters and says so, which Blender, Unreal,
Unity and Godot all read. An `.obj` cannot say what it is in, so it is in meters. For a tool that
wants another unit there is `flesh-carver export --unit mm`, and `flesh-carver set imp.flesh
--height 80m --out kaiju.flesh` sets the size without the window. We have measured this in
Blender only. A resin print is as long as you ask for, whatever the real size is.
