// The Fat tool of Flesh Carver, as in crates/flesh-viewport/src/fat.rs.
import { creature, type Plugin, type Pointer, type Tool, type Vec3 } from "flesh-carver";
import { away } from "./math.ts";

/** This close to the middle counts as the middle, so that it is easy to find again. */
const MIDDLE = 0.04;
/** The least that a drag goes by, relative to the whole creature. */
const REACH = 0.15;

interface Kneading {
  bone: [Vec3, Vec3];
  facing: Vec3;
  from: number;
  reach: number;
  fat: number;
  spot?: { point: string; share: number; fat: number }[];
  hasMoved: boolean;
}

const clamp = (n: number) => Math.min(1, Math.max(-1, n));

const fat: Tool<Kneading, { spot: boolean }> = {
  press(pointer, { spot }) {
    const touch = creature.touch(pointer);
    if (!touch) return;
    const from = away(touch.bone, pointer.facing, pointer);
    if (from === undefined) return;
    return {
      bone: touch.bone,
      facing: pointer.facing,
      from,
      reach: Math.max(...touch.radii, REACH * creature.size),
      fat: creature.fat,
      spot: spot ? creature.around(touch) : undefined,
      hasMoved: false,
    };
  },

  move(held, pointer: Pointer) {
    const now = away(held.bone, held.facing, pointer);
    if (now === undefined) return;
    const by = (now - held.from) / held.reach;
    // A click that shakes a little changes nothing.
    if (!held.hasMoved && Math.abs(by) < 0.03) return;
    held.hasMoved = true;
    if (!held.spot) {
      creature.fat = held.fat + by;
      return;
    }
    creature.setFatAt(held.spot.map(({ point, share, fat }) => {
      const to = clamp(held.fat + fat + by * share) - held.fat;
      return { point, fat: Math.round((Math.abs(to) < MIDDLE ? 0 : to) * 100) / 100 };
    }));
  },
};

export default {
  commands: {
    starve: ({ by }: { by: number }) => {
      creature.fat = clamp(creature.fat - by);
    },
  },
  tools: { fat },
} satisfies Plugin;
