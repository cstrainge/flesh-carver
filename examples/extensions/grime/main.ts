// Paints a mask by what the skin is like. All that this brush is is in this file.
import { type Brush, creature, Path, type Plugin, type Stroke, type Tool, type Vec3 } from "flesh-carver";

/** A speck of dirt, with an uneven edge. */
const SPECK: Brush<"full"> = {
  name: "speck",
  numbers: ["full"],
  formula: `
    detail = 0.4
    spares = 0
    rough = 0.3 * noise(side * 4 + count, ahead * 4, up * 4)
    cover = full * press * fade(clamp(away + rough, 0, 1)) * fade(away)`,
};

/** How many specks go next to each other over the width of the brush. */
const ACROSS = 7;

const cross = (a: Vec3, b: Vec3): Vec3 => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];

const unit = (a: Vec3): Vec3 => {
  const long = Math.hypot(...a) || 1;
  return [a[0] / long, a[1] / long, a[2] / long];
};

interface Held {
  stroke: Stroke<"full">;
  path: Path;
  width: number;
  last: Vec3;
}

const grime: Tool<Held, { width: number; deep: number }> = {
  press(pointer, { width: wide }) {
    const at = creature.touch(pointer)?.at;
    if (!at) return;
    const width = wide * creature.size;
    const stroke = creature.stroke({ brush: SPECK, width: 1.5 * width / ACROSS, strength: 1, at, mask: "grime" });
    if (!stroke) return;
    return { stroke, width, last: at, path: new Path({ trails: 0.3, leaps: 3 * width, step: () => width / ACROSS }) };
  },

  move(held, pointer, { deep }) {
    const { stroke, path, width } = held;
    const hits = creature.trace(pointer.way);
    const steps = pointer.way.flatMap(({ press }, i) => [...path.follow(hits[i], press)]);
    const middles = steps.flatMap((step) => step === "lift" ? [] : [step]);
    const { eye } = pointer;
    const rays: { eye: Vec3; ray: Vec3 }[] = [];
    const presses: number[] = [];
    creature.skin(middles.map((step) => step.at), width / ACROSS).forEach(({ at, out }, i) => {
      const way: Vec3 = [at[0] - held.last[0], at[1] - held.last[1], at[2] - held.last[2]];
      const aside = cross(out, way);
      const long = Math.hypot(...aside);
      held.last = at;
      if (!long) return;
      for (let n = 0; n < ACROSS; n++) {
        const far = ((n + 0.5) / ACROSS - 0.5) * width / long;
        const ray: Vec3 = [0, 1, 2].map((k) => at[k] + aside[k] * far - eye[k]) as Vec3;
        rays.push({ eye, ray: unit(ray) });
        presses.push(middles[i].press);
      }
    });
    // Each speck lands on the skin and looks for itself how hollow it is there.
    const specks = creature.trace(rays).flatMap((at, i) => at ? [{ at, press: presses[i] }] : []);
    const skin = creature.skin(specks.map((speck) => speck.at), width / ACROSS);
    const dabs = specks.flatMap((speck, i) => {
      const full = Math.min(1, Math.max(0, (skin[i].hollow - 0.15 * deep) * 12));
      return full > 0.02 ? [{ ...speck, full }] : [];
    });
    stroke.dab(dabs);
  },
};

export default { tools: { grime } } satisfies Plugin;
