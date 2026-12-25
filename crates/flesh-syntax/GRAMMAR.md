# The `.flesh` grammar

The specification shows the format through two examples in section 7 and has no
formal grammar. This is the grammar the parser accepts, followed by each place
where the specification leaves room for more than one reading.

Where the specification gave no answer, the parser usually takes the stricter
reading. Loosening a rule later keeps every existing file valid. Tightening one
does not.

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
param       = NAME "=" expr ("[" range "]")? ("rand" "(" range ")")? NL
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

NAME        = [A-Za-z_][A-Za-z0-9_]*
NUMBER      = digits ("." digits)? (("e" | "E") ("+" | "-")? digits)? "deg"?
COLOR       = "#" and six hex digits
STRING      = '"' and any characters except '"' and a line break '"'
COMMENT     = "//" to the end of the line
```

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
3. **`0..1`.** A dot belongs to a number only when a digit follows it, so this
   is a range from 0 to 1. `1.` and `.5` are errors.
4. **Units.** Only `deg` appears. Any other suffix, such as `rad` or `cm`, is an
   error. The tree keeps `42deg` as 42 with a degrees flag and converts nothing.
5. **Colors.** Only six-digit colors appear. `#RGB` and `#RRGGBBAA` are errors.
6. **Strings.** Only `layer("...")` uses them. There are no escapes, so a
   backslash is an ordinary character.
7. **Names.** ASCII only. Non-ASCII text is fine in comments and strings.

### Structure

8. **Prototype or trait.** `base_biped + trait_emaciated` gives both the same
   syntax, and only the prefixes tell them apart. The tree keeps one ordered
   list, and name resolution finds out which is which. See
   [Inheritance](#inheritance-proposed) for how they combine.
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
17. **Bounds and `rand`.** Each is optional, but bounds come first. Defaults and
    range ends can be any expression. The parser does not check that a default
    lies within its bounds.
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

## Inheritance (proposed)

The parser does not combine creatures. These are the proposed rules for the
stage that will.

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
2. A block with the same name as an inherited one changes it. Properties it does
   not mention stay as they were. A new name adds a new block.
3. `=` replaces the value so far, so the last layer to set a property wins. A
   compound operator adjusts the value so far, so several traits can each
   shrink the same radius. On a list, it applies to every element.
4. A compound operator on a property that no earlier layer has set is an error,
   and so is reusing a name for a different type of primitive.
5. A parameter replaces the inherited one of the same name. Bounds or `rand`
   that it leaves out are kept.
6. Reactions from every layer run, in layer order.
7. The first name in the list may be a creature or a trait. Every later name
   must be a trait.
