// What a plugin can import from "flesh-carver". Nothing in here can touch anything by itself:
// every function asks the app, which decides.

declare const Deno: { core: { ops: { op_next(): string; op_send(text: string): void } } };
const { op_next, op_send } = Deno.core.ops;
// The rest of the engine is not for plugins. This file runs before any of theirs.
delete (globalThis as any).Deno;
delete (globalThis as any).__bootstrap;

export type Vec3 = [x: number, y: number, z: number];

function ask(what: object): any {
  op_send(JSON.stringify({ is: "ask", ask: what }));
  const answer = JSON.parse(op_next());
  if ("no" in answer) throw new Error(answer.no);
  return answer.ok;
}

/** Where the pointer is: a line from the eye into the scene. */
export interface Pointer {
  eye: Vec3;
  ray: Vec3;
  /** The way that the view faces. */
  facing: Vec3;
  /** Where it is on the picture. */
  at: [number, number];
  /** How hard the pen presses, from 0 to 1. A mouse always does fully. */
  press: number;
  /** For a tool that draws: all of the way since the last move, in small steps, up to here. */
  way: Pointer[];
}

/** What can be under the pointer. */
export type Kind = "string" | "lock" | "scar" | "eye" | "plate" | "muscle" | "web" | "joint";

/** Something that a drag or a click can take hold of. It is only good until the next press. */
export interface Part {
  kind: Kind;
  id: number;
}

/** A mark where two parts touch. */
export interface Meeting {
  isFused: boolean;
  id: number;
}

/** A place on the skin. */
export interface Touch {
  at: Vec3;
  /** The part whose flesh it is. */
  part: string;
  /** The ends of the bone under it, and how thick the flesh is there. */
  bone: [Vec3, Vec3];
  radii: [number, number];
}

/** What the skin is like at a place, as far around as was asked. */
export interface Skin {
  at: Vec3;
  /** The way out of it. */
  out: Vec3;
  /** Above zero in a hollow, and below on what stands out. */
  hollow: number;
  /** The way that it bends the least, such as along a limb, a ridge or a groove. */
  runs: Vec3;
  /** The part whose flesh it is, its bone, and how thick the flesh is at both ends of that. */
  part?: string;
  bone?: [Vec3, Vec3];
  radii?: [number, number];
  /** The nearest muscle, if one is that near, and how deep it is under the skin. */
  muscle?: string;
  deep?: number;
}

/**
 * What a brush does to the skin around each dab, as a formula for each place. The app runs it over
 * all of the clay there, and keeps it in the creature's file with the strokes.
 *
 * Each line is `name = formula`. All lengths are in widths of the brush. What the lines say:
 *
 * - `rise`: how far the skin moves out there. Below zero it moves in.
 * - `evens`: how much of the way it goes to being as even as the skin around it, from 0 to 1.
 * - `cover`: how much of a mask it paints there, from 0 to 1. Where dabs overlap, the one that covers
 *   the most counts. A stroke with a `strength` below zero wipes off instead. It needs a `mask`.
 * - `from_side`, `from_ahead`, `from_up`: where the skin there is brought from. A formula with none
 *   of the two above carries fine detail along whole. With `rise`, it ends up as fine as the brush.
 *
 * What a formula can look at:
 *
 * - `side`, `ahead`, `up`: where the place is from the middle of the dab, across the stroke, along
 *   it and out of the skin. `away` is how far that is in all. Nothing past 1 is changed.
 * - `depth`: how far it is above the skin. `body` is the same for the body without clay.
 * - `clay`: how high the clay is there. `before` is how high it was before the stroke. For `cover`
 *   these are how much paint there is, and nothing here sees the clay. `creature.skin` does.
 * - `hollow`: above zero in a hollow, and below on what stands out.
 * - `level`: how far it is above the plane that the skin around the dab is nearest to.
 * - `muscle`: how far it is above the nearest muscle.
 * - `bony`: how far the bones below would push the skin out if they showed.
 * - `folds`: how far the skin would fold there when the limb bends.
 * - `x`, `y`, `z`: where it is on the creature, for patterns that go on from dab to dab.
 * - `press`, `strength`, `count`: how hard the pen presses, how strong the brush is, and which dab
 *   of the stroke it is. `grain` is how fine the clay is, `steep` how steep it is piled up, and
 *   `gape` how far a wound here would open.
 * - The `numbers` of the brush, which each dab brings along. `size` makes a dab smaller, as a part
 *   of the width. `turn` turns it to the left of the stroke's way, in degrees.
 *
 * What it can do with that: `+ - * /`, `min`, `max`, `pow`, `abs`, `sqrt`, `exp`, `log`, `sin`,
 * `cos`, `tanh`, `floor`, `sign`, `clamp(x, low, high)`, `mix(a, b, share)`, `pick(x, a, b)`, which
 * is `a` where `x` is above zero, `smooth(low, high, x)`, which goes from 0 to 1, `noise(x, y, z)`,
 * and `fade(x)`, which goes from 1 at 0 to 0 at 1 without a kink.
 *
 * And what it can say about all of the brush, each as a plain number: `detail`, how narrow the
 * narrowest thing is that it makes, `blur`, how far off `evens` looks, `spacing`, how far apart the
 * dabs are, and `spares = 0` for one that also works on thin limbs that it only crosses.
 */
export interface Brush<Name extends string = never> {
  name: string;
  formula: string;
  numbers?: readonly Name[];
}

/** One touch of a brush. */
export type Dab<Name extends string = never> = {
  /** On the skin. */
  at: Vec3;
  press?: number;
} & { [name in Name]: number };

/** A stroke that is being made. It ends with the drag, or when another one starts. */
export interface Stroke<Name extends string = never> {
  dab(dabs: Dab<Name>[]): void;
  /** Takes the brush off the skin. What comes next does not join up with what was. */
  lift(): void;
  end(): void;
}

export interface Point {
  name: string;
  /** The point before it on the body, if there is one. */
  parent?: string;
  at: Vec3;
  radius: number;
}

/** The creature on the table. All changes of one run or one drag are one step to undo. */
export const creature = {
  /** What the pointer is on, if it is on the skin. */
  touch: (pointer: Pointer): Touch | undefined =>
    ask({ op: "touch", eye: pointer.eye, ray: pointer.ray }) ?? undefined,
  /** Where each of these meets the skin. The clay of the stroke in hand does not count. */
  trace: (pointers: Pick<Pointer, "eye" | "ray">[]): (Vec3 | undefined)[] => {
    if (!pointers.length) return [];
    const hits = ask({ op: "trace", eye: pointers[0].eye, rays: pointers.map((p) => p.ray) });
    return hits.map((hit: Vec3 | null) => hit ?? undefined);
  },
  /** What the skin is like at these places, as far around as `reach`. */
  skin: (at: Vec3[], reach: number): Skin[] => at.length ? ask({ op: "skin", at, reach }) : [],
  /**
   * Starts a stroke at a place on the skin. With a `mask` it paints the one of that name, which is
   * made if there is none. Nothing if the brush cannot do anything there, or the mask is locked.
   */
  stroke<Name extends string = never>(
    { brush, width, strength, at, mask }: {
      brush: Brush<Name>;
      width: number;
      strength: number;
      at: Vec3;
      mask?: string;
    },
  ): Stroke<Name> | undefined {
    if (!ask({ op: "stroke", brush, width, strength, at, mask })) return;
    const names = brush.numbers ?? [];
    return {
      dab(dabs) {
        if (!dabs.length) return;
        ask({
          op: "dabs",
          dabs: dabs.map((dab) => ({
            at: dab.at,
            press: dab.press ?? 1,
            numbers: names.map((name) => dab[name]),
          })),
        });
      },
      lift: () => ask({ op: "lift" }),
      end: () => ask({ op: "endStroke" }),
    };
  },
  /** The points around a place, how much each goes along with it, and its own fat. */
  around: (touch: Touch): { point: string; share: number; fat: number }[] =>
    ask({ op: "around", part: touch.part, at: touch.at }),
  points: (): Point[] => ask({ op: "points" }),
  /** How big all of it is, from the middle. */
  get size(): number { return ask({ op: "size" }); },
  /** From -1, skin and bones, to 1, plump. */
  get fat(): number { return ask({ op: "fat" }); },
  set fat(to: number) { ask({ op: "setFat", to }); },
  setFatAt: (spots: { point: string; fat: number }[]): void => {
    ask({ op: "setFatAt", spots: spots.map((s) => [s.point, s.fat]) });
  },
  /** The mark under the pointer where two parts touch. */
  meeting: (pointer: Pointer): Meeting | undefined => ask({ op: "meeting", pointer: pointer.at }) ?? undefined,
  /** Melts them together, or lets them come apart. False if the creature's file keeps that from changing. */
  fuse: (meeting: Meeting, fuses: boolean): boolean => ask({ op: "fuse", id: meeting.id, fuses }),
  /** What of this kind is under the pointer. */
  under: (pointer: Pointer, kind: Kind): Part | undefined =>
    ask({ op: "under", pointer: pointer.at, kind }) ?? undefined,
  /** Takes it off the creature. */
  remove: (part: Part): void => { ask({ op: "remove", id: part.id }); },
  /** Grows a new limb out of the bone between two points. Returns the name of its tip. */
  grow: (limb: { from: string; toward: string; along: number; tip: Vec3; radii: [number, number] }): string =>
    ask({ op: "grow", ...limb }),
};

/** Files and folders that the person picked, by the name of the input. */
export const files = {
  read: (input: string): string => ask({ op: "read", input }),
};

/** Works on a copy, so the creature on the table stays as it is. */
export const copies = {
  export: (copy: { name: string; sliders: Record<string, number>; into: string }): void =>
    ask({ op: "export", ...copy }),
};

/** Tells how far it is, from 0 to 1. */
export function progress(share: number, says: string): void {
  ask({ op: "progress", share, says });
}

export interface Tool<Held, Inputs> {
  /** Returns what the drag needs to remember, or nothing if there is nothing to take hold of. */
  press(pointer: Pointer, inputs: Inputs): Held | undefined;
  /** A tool that only clicks has none. */
  move?(held: Held, pointer: Pointer, inputs: Inputs): void;
  /** The drag is over. */
  release?(held: Held, inputs: Inputs): void;
}

/** A hand that shakes less: it trails behind the pointer, and goes in even steps. */
export class Path {
  #last?: Vec3;
  #tip?: Vec3;
  #end?: Vec3;
  #press = 1;

  /**
   * `trails` is how much of the way to the pointer it goes for each place that the pointer was, up
   * to 1. A leap further than `leaps` is a new line, because it went past an edge onto something
   * behind it.
   */
  constructor(readonly options: { trails: number; leaps: number; step: (press: number) => number }) {}

  /** The steps to this place. `lifts` says that they are not joined to those before. */
  *follow(at: Vec3 | undefined, press: number): Generator<{ at: Vec3; press: number } | "lift"> {
    const last = this.#last;
    if (!at || !last || distance(last, at) >= this.options.leaps) {
      yield* this.lift();
      if (!at) return;
      this.#last = this.#tip = this.#end = at;
      this.#press = press;
      yield { at, press };
      return;
    }
    yield* this.#walk(mix(this.#tip!, at, this.options.trails), press);
    this.#last = at;
  }

  /** Lets it catch up with the pointer, and ends the line. */
  *lift(): Generator<{ at: Vec3; press: number } | "lift"> {
    if (!this.#last) return;
    yield* this.#walk(this.#last, this.#press);
    this.#last = undefined;
    yield "lift";
  }

  *#walk(to: Vec3, press: number): Generator<{ at: Vec3; press: number }> {
    this.#tip = to;
    for (;;) {
      const step = this.options.step(this.#press);
      const left = distance(this.#end!, to);
      if (!(step > 0) || left < step) return;
      // As even as the way, or it would come out in steps.
      this.#press += (press - this.#press) * (step / left);
      this.#end = mix(this.#end!, to, step / left);
      yield { at: this.#end, press: this.#press };
    }
  }
}

export const mix = (a: Vec3, b: Vec3, share: number): Vec3 => [
  a[0] + (b[0] - a[0]) * share,
  a[1] + (b[1] - a[1]) * share,
  a[2] + (b[2] - a[2]) * share,
];
export const distance = (a: Vec3, b: Vec3): number => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
export const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

export interface Plugin {
  commands?: Record<string, (inputs: any) => unknown>;
  tools?: Record<string, Tool<any, any>>;
}

/** Only for the app. */
export function serve(plugin: Plugin): never {
  const log = (...what: unknown[]) =>
    op_send(JSON.stringify({ is: "log", text: what.map(String).join(" ") }));
  (globalThis as any).console = { log, info: log, warn: log, error: log, debug: log };
  // What is the same for all of the way is only sent once.
  const whole = (pointer: any): Pointer => {
    const { eye, facing } = pointer;
    const way = pointer.way.map((one: any) => ({ ...one, eye, facing, way: [] }));
    return { ...pointer, way };
  };
  let held: { tool: Tool<any, any>; what: any; inputs: any } | undefined;
  op_send(JSON.stringify({ is: "ready" }));
  for (;;) {
    const told = JSON.parse(op_next());
    try {
      let value: unknown = null;
      switch (told.is) {
        case "run":
          value = plugin.commands![told.command](told.inputs);
          break;
        case "press": {
          const tool = plugin.tools![told.tool];
          const what = tool.press(whole(told.pointer), told.inputs);
          held = what === undefined ? undefined : { tool, what, inputs: told.inputs };
          value = held !== undefined;
          break;
        }
        case "move":
          held?.tool.move?.(held.what, whole(told.pointer), held.inputs);
          break;
        case "release":
          held?.tool.release?.(held.what, held.inputs);
          held = undefined;
          break;
      }
      op_send(JSON.stringify({ is: "done", value: value ?? null }));
    } catch (error: any) {
      op_send(JSON.stringify({ is: "failed", why: String(error?.stack ?? error) }));
    }
  }
}
