# Saving and the creature file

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
