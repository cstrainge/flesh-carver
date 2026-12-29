# Record what annoys you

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
