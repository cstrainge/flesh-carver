// The Cut tool of Flesh Carver: a click takes off what is under the pointer.
import { creature, type Kind, type Plugin, type Tool } from "flesh-carver";

/** What lies on top or is hard to hit comes before what is under it. */
const FIRST: Kind[] = ["string", "lock", "scar", "eye", "plate", "muscle", "web", "joint"];

const cut: Tool<true, {}> = {
  press(pointer) {
    for (const kind of FIRST) {
      const part = creature.under(pointer, kind);
      if (!part) continue;
      creature.remove(part);
      return true;
    }
  },
};

export default { tools: { cut } } satisfies Plugin;
