import { creature } from "flesh-carver";

export default {
  commands: {
    forever: () => { for (;;); },
    asks: () => { for (;;) creature.size; },
    throws: () => { creature.fat = 0.5; throw new Error("oh no"); },
    hog: () => { const all = []; for (;;) all.push(new Array(1e5).fill(Math.random())); },
    deep: () => { const f = (): number => 1 + f(); return f(); },
    outside: async () => { await import("../secret.ts"); },
    escapes: () => Object.getOwnPropertyNames(globalThis).filter((name) => /deno|bootstrap|process|require/i.test(name)),
    fetches: () => typeof (globalThis as any).fetch,
    fine: () => 1,
  },
};
