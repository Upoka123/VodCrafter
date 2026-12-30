// Builds, signs and publishes a release that installed apps pick up by themselves.
// Usage: node scripts/release.mjs <version> [--notes "What is new"] [--dry]
// The signing key is read from ~/.tauri/vodcrafter.key and never leaves this computer.
import { execFileSync, execSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const REPO = "Upoka123/VodCrafter";
const [version] = process.argv.slice(2);
const dry = process.argv.includes("--dry");
const n = process.argv.indexOf("--notes");
if (!/^\d+\.\d+\.\d+$/.test(version ?? "")) throw new Error("Usage: node scripts/release.mjs <major.minor.patch> [--notes TEXT] [--dry]");
const run = (c) => execSync(c, { stdio: "inherit" });
const out = (c) => execSync(c).toString().trim();
const key = process.env.TAURI_SIGNING_PRIVATE_KEY_PATH ?? join(homedir(), ".tauri", "vodcrafter.key");
if (!existsSync(key)) throw new Error(`The signing key is missing: ${key}. Without it installed apps refuse the update.`);

// One version everywhere.
const edit = (file, from, to) => {
  const s = readFileSync(file, "utf8");
  if (!from.test(s)) throw new Error(`no version in ${file}`);
  writeFileSync(file, s.replace(from, to));
};
edit("Cargo.toml", /^version = "[^"]+"/m, `version = "${version}"`);
edit("package.json", /"version": "[^"]+"/, `"version": "${version}"`);
edit("src-tauri/tauri.conf.json", /"version": "[^"]+"/, `"version": "${version}"`);
run("npm install --package-lock-only --ignore-scripts --no-audit --no-fund");
run("cargo update --workspace");
run("node scripts/notices.mjs");

if (!dry) {
  if (out("git branch --show-current") !== "main") throw new Error("Releases are made from main.");
  if (out("git tag -l v" + version)) throw new Error(`v${version} exists already.`);
}

process.env.TAURI_SIGNING_PRIVATE_KEY = readFileSync(key, "utf8").trim();
process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ??= "";
run("npx tauri build");

const built = `target/release/bundle/nsis/VodCrafter_${version}_x64-setup.exe`;
const dir = "target/release/publish";
mkdirSync(dir, { recursive: true });
// A second copy with a fixed name, so the download link in the README never changes.
const setup = `${dir}/VodCrafter_${version}_x64-setup.exe`;
const latest = `${dir}/VodCrafter-Setup.exe`;
copyFileSync(built, setup);
copyFileSync(built, latest);
const notes = n > 0 ? process.argv[n + 1] : `VodCrafter ${version}`;
writeFileSync(
  `${dir}/latest.json`,
  JSON.stringify({ version, notes, pub_date: new Date().toISOString(), platforms: { "windows-x86_64": { signature: readFileSync(`${built}.sig`, "utf8").trim(), url: `https://github.com/${REPO}/releases/download/v${version}/VodCrafter_${version}_x64-setup.exe` } } }, null, 2),
);
if (dry) {
  console.log(`Built ${setup}; nothing was published.`);
  process.exit();
}

if (out("git status --porcelain")) {
  run("git add -A");
  execFileSync("git", ["commit", "-m", `Release ${version}`], { stdio: "inherit" });
}
run(`git tag v${version}`);
run(`git push origin main v${version}`);
// As a draft first: apps never see a release whose files are still being uploaded.
execFileSync("gh", ["release", "create", `v${version}`, setup, latest, `${dir}/latest.json`, "--repo", REPO, "--title", `VodCrafter ${version}`, "--notes", notes, "--draft"], { stdio: "inherit" });
execFileSync("gh", ["release", "edit", `v${version}`, "--repo", REPO, "--draft=false", "--latest"], { stdio: "inherit" });
console.log(`Published v${version}.`);
