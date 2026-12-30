import type { Pointer, Vec3 } from "flesh-carver";

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const add = (a: Vec3, b: Vec3): Vec3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const times = (a: Vec3, n: number): Vec3 => [a[0] * n, a[1] * n, a[2] * n];
const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
/** What is left of `a` without what goes along `b`. */
const reject = (a: Vec3, b: Vec3): Vec3 => sub(a, times(b, dot(a, b) / dot(b, b)));

/** How far the pointer is from a bone, on the plane through it that faces the view. */
export function away([start, end]: [Vec3, Vec3], facing: Vec3, { eye, ray }: Pointer) {
  const middle = times(add(start, end), 0.5);
  const t = dot(sub(middle, eye), facing) / dot(ray, facing);
  const across = reject(sub(end, start), facing);
  const at = sub(add(eye, times(ray, t)), middle);
  const off = dot(across, across) > 1e-12 ? reject(at, across) : at;
  const length = Math.sqrt(dot(off, off));
  return Number.isFinite(length) && t > 0 ? length : undefined;
}
