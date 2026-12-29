// The Fuse tool of Flesh Carver: a click on a mark melts two parts together, or lets them
// come apart again.
import { creature, type Plugin, type Tool } from "flesh-carver";

const fuse: Tool<true, {}> = {
  press(pointer) {
    const meeting = creature.meeting(pointer);
    if (!meeting) return;
    if (!creature.fuse(meeting, !meeting.isFused)) {
      throw new Error("These two are fused in another creature.");
    }
    return true;
  },
};

export default { tools: { fuse } } satisfies Plugin;
