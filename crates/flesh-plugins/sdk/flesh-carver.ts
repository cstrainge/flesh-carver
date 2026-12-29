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
}

export interface Plugin {
  commands?: Record<string, (inputs: any) => unknown>;
  tools?: Record<string, Tool<any, any>>;
}

/** Only for the app. */
export function serve(plugin: Plugin): never {
  const log = (...what: unknown[]) =>
    op_send(JSON.stringify({ is: "log", text: what.map(String).join(" ") }));
  (globalThis as any).console = { log, info: log, warn: log, error: log, debug: log };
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
          const what = tool.press(told.pointer, told.inputs);
          held = what === undefined ? undefined : { tool, what, inputs: told.inputs };
          value = held !== undefined;
          break;
        }
        case "move":
          held?.tool.move?.(held.what, told.pointer, held.inputs);
          break;
      }
      op_send(JSON.stringify({ is: "done", value: value ?? null }));
    } catch (error: any) {
      op_send(JSON.stringify({ is: "failed", why: String(error?.stack ?? error) }));
    }
  }
}
