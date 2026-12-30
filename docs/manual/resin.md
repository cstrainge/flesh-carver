# Print it in resin

**File > Export for resin printing** saves one closed solid as an `.stl`, in the pose the creature is
in. Eyes, teeth, plates, sculpted detail and scars are all part of its real surface. Hair comes out
as solid locks with furrows along them, and feathers as blades with barbs.

- Pick how long its longest side should be, solid or hollow, and how thick the walls are.
- A hollow one gets drain holes, placed low, behind or below, where they show least. Parts too
  small to drain are left solid.
- Thin bones, plates, hair and feathers are thickened enough to print. It tells you if a part would come off
  loose.
- Larger than your printer? Pick **Pieces with pegs**. It cuts where there is little to cut and
  gives you a folder of numbered pieces, from the ground up, with pegs and holes to glue them by.
  You set the longest piece and the room around the pegs.
- Supports are up to your slicer.

From the command line: `flesh-carver print imp.flesh --size 150 --hollow 2 --out imp.stl`.

To cut it up, add `--pieces 120` for the longest piece in millimeters, and `--gap 0.3` if pegs sit
too tight.
