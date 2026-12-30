// Vitest loads itself twice when the drive letter is lower case, which editors on Windows often use.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url)).replace(/^[a-z]:/, (d) => d.toUpperCase());
process.exit(spawnSync(process.execPath, [`${root}node_modules/vitest/vitest.mjs`, "run", ...process.argv.slice(2)], { cwd: root, stdio: "inherit" }).status ?? 1);
