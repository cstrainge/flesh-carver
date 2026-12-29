import { copies, files, type Plugin, progress } from "flesh-carver";

export default {
  commands: {
    export: () => {
      const [head, ...rows] = files.read("table").split(/\r?\n/).filter((line) => line.trim())
        .map((line) => line.split(",").map((cell) => cell.trim()));
      const failed: string[] = [];
      rows.forEach(([name, ...cells], i) => {
        progress(i / rows.length, `${name}, ${i + 1} of ${rows.length}`);
        try {
          const sliders = Object.fromEntries(cells.map((cell, k) => {
            const at = Number(cell);
            if (cell === "" || Number.isNaN(at)) throw new Error(`${head[k + 1]} is "${cell}", which is no number`);
            return [head[k + 1], at];
          }));
          copies.export({ name, sliders, into: "into" });
        } catch (error) {
          failed.push(`Row ${i + 2}, ${name}: ${(error as Error).message}`);
        }
      });
      return { made: rows.length - failed.length, failed };
    },
  },
} satisfies Plugin;
