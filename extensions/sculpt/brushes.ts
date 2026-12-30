// What each brush does to the clay. How the lines are read is told at `Brush` in flesh-carver.ts.

/** Shared by all: how much this dab does, and how to stay near the skin that it is on. */
const NEAR = `
  much = strength * press
  flat = fade((abs(up) - 0.2) / 0.4)
  by_body = fade(abs(body) / 0.45 - 0.4)`;

/** How far apart dabs are, in widths. What each does is divided by how many of them overlap. */
export const SPACING = 0.15;

export const FORMULAS: Record<string, string> = {
  /** Fills up to a plane a little above the skin, so hollows fill first. */
  Clay: `${NEAR}
    thick = 0.6
    lift = 1.25 * (0.05 * min(10 * abs(much), 1) + 0.3 * abs(much))
    near = 0.35 * fade((abs(side) - 0.2) / 0.65) * fade((abs(ahead) - 0.3) / 0.6)
    near_too = near * fade((away - 0.7) / 0.3) * flat
    missing = max(sign(much) * (depth - up) + lift * fade(abs(ahead)), 0)
    rise = sign(much) * near_too * missing * missing / (missing + 0.3 * lift)`,

  /** Swells the skin, and eases off where it is piled up steeply already. */
  Inflate: `${NEAR}
    near = fade(away) * fade((-up - 0.2) / 0.4) / 7.1111
    piled = pick(steep - 1.3, depth * (1 - 1 / steep), 0)
    rise = near * (0.35 * much + piled)`,

  /** Takes off what stands above the plane that the skin around is nearest to, or fills up to it. */
  Flat: `${NEAR}
    thick = 0.6
    beside = pick(max(up, 0) * much, (up - 0.2) / 0.3, (abs(up) - 0.45) / 0.4)
    near = 0.4 * abs(much) * fade(away) * fade(beside)
    wanted = pick(much, max(depth, level), min(depth, level))
    far = max(min(depth, wanted), -max(depth, wanted))
    rise = (depth - wanted) * near * fade((far - 0.05) / 0.15)`,

  /** A sharp line, with the skin drawn in to it from both sides. */
  Crease: `${NEAR}
    detail = 0.25
    thick = 0.6
    near = fade(away) * fade(abs(side) * 2) * flat / 7.1111
    round = 3 * grain
    edge = sqrt(side * side + round * round) - round
    from_side = 0.4 * abs(much) * side * near
    rise = -0.35 * much * exp(-4.5 * edge) * near`,

  /** Draws the clay together under the middle of the stroke, or pushes it apart. */
  Pinch: `${NEAR}
    detail = 0.5
    thick = 0.6
    from_side = 0.9 * much * side * fade(away) * flat / 7.1111`,

  Smooth: `${NEAR}
    evens = 0.7 * abs(much) * fade(away) * flat`,

  /** Brings out the folds that the limb would make when it bends. */
  Folds: `${NEAR}
    detail = 0.5
    thick = 0.6
    rise = folds * fade(away) * by_body * much / 7.1111`,

  /** Lets the bone below show. Knuckles are in a row, so fingers next to it are not spared. */
  Bone: `${NEAR}
    spares = 0
    detail = 0.5
    thick = 0.6
    rise = bony * fade(away) * by_body * much / 7.1111`,
};
