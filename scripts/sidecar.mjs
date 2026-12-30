// Builds the command line companion and puts it where the bundler expects it.
import { execSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";

const triple = execSync("rustc -vV").toString().match(/host: (\S+)/)[1];
const ext = process.platform === "win32" ? ".exe" : "";
const debug = process.argv.includes("--debug");
execSync(`cargo build -p vodcrafter-cli ${debug ? "" : "--release"}`, { stdio: "inherit" });
mkdirSync("src-tauri/binaries", { recursive: true });
copyFileSync(`${process.env.CARGO_TARGET_DIR ?? "target"}/${debug ? "debug" : "release"}/vodcrafter-cli${ext}`, `src-tauri/binaries/vodcrafter-cli-${triple}${ext}`);
