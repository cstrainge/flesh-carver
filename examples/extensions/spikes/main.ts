import { creature, type Plugin, progress, type Vec3 } from "flesh-carver";

/** Dice that fall the same way every time. */
function dice(seed: number) {
  let state = seed * 2654435761 >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const lerp = (a: Vec3, b: Vec3, t: number) => a.map((n, i) => n + (b[i] - n) * t) as Vec3;
const unit = (a: Vec3) => a.map((n) => n / Math.hypot(...a)) as Vec3;

function grow({ count, length, chaos, seed }: Record<string, number>) {
  const roll = dice(seed);
  const spikes = new Set<string>();
  const bones = () => {
    // Again for each one, because a spike splits the limb that it grows on.
    const points = creature.points();
    return points.flatMap((end) => {
      const start = points.find((point) => point.name === end.parent);
      return start && start.radius > 0 && !spikes.has(end.name) ? [{ start, end }] : [];
    });
  };
  if (bones().length === 0) throw new Error("There is no limb to grow spikes on.");
  let missed = 0;
  while (spikes.size < count && missed < 50) {
    const i = spikes.size;
    progress(i / count, `Spike ${i + 1} of ${count}`);
    const all = bones();
    const { start, end } = all[Math.floor(roll() * all.length)];
    const along = 0.15 + 0.7 * roll();
    const base = lerp(start.at, end.at, along);
    const radius = start.radius + (end.radius - start.radius) * along;
    const bone = unit(end.at.map((n, k) => n - start.at[k]) as Vec3);
    const any: Vec3 = [roll() - 0.5, roll() - 0.5, roll() - 0.5];
    const off = any.map((n, k) => n - bone[k] * any.reduce((sum, m, j) => sum + m * bone[j], 0));
    const long = radius * (1 + length * (1 - chaos * roll()));
    const out = unit(off as Vec3);
    const tip = base.map((n, k) => n + out[k] * long) as Vec3;
    try {
      spikes.add(creature.grow({ from: start.name, toward: end.name, along, tip, radii: [radius * 0.3, radius * 0.05] }));
    } catch {
      // Not every bone lets something grow anywhere, so try another place.
      missed++;
    }
  }
  const grown = spikes.size;
  if (grown < count) throw new Error(`Only ${grown} of ${count} spikes found a place.`);
}

export default { commands: { grow } } satisfies Plugin;
