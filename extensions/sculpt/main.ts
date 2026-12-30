import { type Brush, creature, Path, type Plugin, type Pointer, type Stroke, type Tool } from "flesh-carver";
import { FORMULAS, SPACING } from "./brushes.ts";

interface Inputs {
  brush: string;
  width: number;
  /** Below zero it digs. */
  strength: number;
  /** Whether a pen that presses less makes it narrower too. */
  tapers: boolean;
}

interface Held {
  stroke: Stroke<"size">;
  path: Path;
}

/** How much of its width a brush has when it is pressed this hard. */
const part = (press: number, tapers: boolean) => tapers ? 0.2 + 0.8 * press : 1;

const sculpt: Tool<Held, Inputs> = {
  press(pointer, { brush: name, width, strength, tapers }) {
    const [at] = creature.trace([pointer]);
    if (!at) return;
    const brush: Brush<"size"> = {
      // The app knows a stroke by this when it gets changed later.
      name: `sculpt-${name.toLowerCase()}${tapers ? "-tapered" : ""}`,
      formula: FORMULAS[name],
      numbers: tapers ? ["size"] : [],
    };
    const stroke = creature.stroke({ brush, width, strength, at });
    if (!stroke) return;
    const path = new Path({
      // Trailing behind the pointer takes the shake out of the hand.
      trails: 0.35,
      leaps: 3 * width,
      step: (press) => SPACING * width * part(press, tapers),
    });
    const held = { stroke, path };
    draw(held, path.follow(at, pointer.press), tapers);
    return held;
  },

  move({ stroke, path }, pointer: Pointer, { tapers }) {
    const at = creature.trace(pointer.way);
    const steps = pointer.way.flatMap(({ press }, i) => [...path.follow(at[i], press)]);
    draw({ stroke, path }, steps, tapers);
  },

  release(held, { tapers }) {
    draw(held, held.path.lift(), tapers);
  },
};

type Step = ReturnType<Path["follow"]> extends Generator<infer One> ? One : never;

function draw({ stroke }: Held, steps: Iterable<Step>, tapers: boolean): void {
  let dabs: Parameters<Held["stroke"]["dab"]>[0] = [];
  for (const step of steps) {
    if (step === "lift") {
      stroke.dab(dabs);
      stroke.lift();
      dabs = [];
    } else {
      dabs.push({ ...step, size: part(step.press, tapers) });
    }
  }
  stroke.dab(dabs);
}

export default { tools: { sculpt } } satisfies Plugin;
