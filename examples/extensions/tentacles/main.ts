// Two brushes that Flesh Carver knows nothing about. All that they are is in this file.
import {
  type Brush, creature, distance, dot, Path, type Plugin, type Pointer, type Stroke, type Tool, type Vec3,
} from "flesh-carver";

const cross = (a: Vec3, b: Vec3): Vec3 => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
const add = (a: Vec3, b: Vec3, much: number): Vec3 => [a[0] + b[0] * much, a[1] + b[1] * much, a[2] + b[2] * much];
const unit = (a: Vec3): Vec3 => {
  const long = Math.hypot(...a) || 1;
  return [a[0] / long, a[1] / long, a[2] / long];
};
const every = (pointer: Pointer) => pointer.way.length ? pointer.way : [pointer];

/** A cup with a thick rim and folds that run into it. */
const SUCKER: Brush<"size" | "deep"> = {
  name: "sucker",
  numbers: ["size", "deep"],
  formula: `
    detail = 0.25
    spares = 0
    spacing = 4
    round = away
    near = fade((abs(up) - 0.3) / 0.5)
    rim = fade((round - 0.62) / 0.3) * smooth(0.25, 0.55, round)
    cup = fade(round / 0.55)
    creases = fade(abs(side * ahead) * 9) * smooth(0.1, 0.4, round) * fade(round / 0.8)
    rise = near * (0.28 * rim - 0.4 * deep * cup - 0.04 * deep * creases)`,
};

interface Rows {
  stroke: Stroke<"size" | "deep">;
  width: number;
  path: Path;
  last?: Vec3;
  gone: number;
  isLeft: boolean;
}

const suckers: Tool<Rows, { size: number; depth: number }> = {
  press(pointer, inputs) {
    const touch = creature.touch(pointer);
    if (!touch) return;
    const width = inputs.size * Math.max(...touch.radii);
    const stroke = creature.stroke({ brush: SUCKER, width, strength: 1, at: touch.at });
    if (!stroke) return;
    const path = new Path({ trails: 0.4, leaps: 4 * width, step: () => 0.15 * width });
    const held = { stroke, width, path, gone: 0, isLeft: true };
    suckers.move!(held, pointer, inputs);
    return held;
  },

  move(held, pointer, { size, depth }) {
    const all = every(pointer);
    const steps = creature.trace(all).flatMap((at, i) => [...held.path.follow(at, all[i].press)]);
    const places = creature.skin(steps.flatMap((step) => step === "lift" ? [] : [step.at]), held.width);
    for (const here of places) {
      const last = held.last ?? here.at;
      held.last = here.at;
      held.gone -= distance(last, here.at);
      if (held.gone > 0 || last === here.at || !here.bone || !here.radii) continue;
      // How thick the limb is right here, which is how big the next one gets.
      const [a, b] = here.bone;
      const long = distance(a, b);
      const along = Math.min(1, Math.max(0, dot(add(here.at, a, -1), add(b, a, -1)) / (long * long || 1)));
      const thick = here.radii[0] + (here.radii[1] - here.radii[0]) * along;
      const own = Math.min(held.width, size * thick);
      const aside = unit(cross(here.out, add(here.at, last, -1)));
      const at = add(here.at, aside, (held.isLeft ? 0.75 : -0.75) * own);
      held.stroke.dab([{ at, size: own / held.width, deep: depth }]);
      held.isLeft = !held.isLeft;
      held.gone = 0.85 * own;
    }
  },
};

/** One bead of a drip. Many of them in a row make a strand. */
const DRIP: Brush<"size" | "full"> = {
  name: "drip",
  numbers: ["size", "full"],
  formula: `
    detail = 0.4
    spares = 0
    spacing = 0.25
    near = fade((abs(up) - 0.4) / 0.6)
    rise = 0.3 * full * near * fade(away)`,
};

interface Wax {
  stroke: Stroke<"size" | "full">;
  path: Path;
  width: number;
  gone: number;
  last?: Vec3;
}

const melt: Tool<Wax, { width: number; heat: number }> = {
  press(pointer, inputs) {
    const at = creature.touch(pointer)?.at;
    if (!at) return;
    const width = inputs.width * creature.size;
    const stroke = creature.stroke({ brush: DRIP, width, strength: 1, at });
    if (!stroke) return;
    const path = new Path({ trails: 0.5, leaps: 3 * width, step: () => 0.2 * width });
    const held = { stroke, path, width, gone: 0 };
    melt.move!(held, pointer, inputs);
    return held;
  },

  move(held, pointer, { heat }) {
    const all = every(pointer);
    const steps = creature.trace(all).flatMap((at, i) => [...held.path.follow(at, all[i].press)]);
    // Where a drip starts. How far it runs differs from one to the next.
    let drips: { at: Vec3; left: number; long: number; way: { at: Vec3; size: number; full: number }[] }[] = [];
    for (const step of steps) {
      if (step === "lift") continue;
      held.gone -= distance(held.last ?? step.at, step.at);
      held.last = step.at;
      if (held.gone > 0) continue;
      const long = held.width * (2 + 10 * heat * step.press * Math.random());
      drips.push({ at: step.at, left: long, long, way: [] });
      held.gone = held.width * (0.3 + 0.4 * Math.random());
    }
    const done = drips;
    // All of them run down the skin together, a bit at a time, and stop where it is level.
    const bit = 0.25 * held.width;
    while (drips.length) {
      const skin = creature.skin(drips.map((drip) => drip.at), 0.3 * held.width);
      drips = drips.filter((drip, i) => {
        const here = skin[i];
        const gone = 1 - drip.left / drip.long;
        // Broad where it starts, a thin strand, then the drop that hangs at the end.
        const drop = Math.exp(-(((drip.left - 1.2 * bit) / (2 * bit)) ** 2));
        const size = 0.36 + 0.3 * Math.exp(-6 * gone) + 0.32 * drop;
        drip.way.push({ at: here.at, size, full: 0.75 * size + 0.55 * drop });
        drip.left -= bit;
        // Straight down, but along the skin.
        const down = add([0, -1, 0], here.out, here.out[1]);
        drip.at = add(here.at, unit(down), bit);
        return drip.left > 0 && Math.hypot(...down) > 0.2;
      });
    }
    for (const { way } of done) {
      held.stroke.dab(way);
      held.stroke.lift();
    }
  },
};

export default { tools: { suckers, melt } } satisfies Plugin;
