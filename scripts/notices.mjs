// Writes THIRD_PARTY_NOTICES.md from the dependencies that end up in the installed program.
import { execSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const read = (c) => execSync(c, { maxBuffer: 1 << 28 }).toString();
const meta = JSON.parse(read("cargo metadata --format-version 1 --locked"));
const byName = new Map(meta.packages.map((p) => [`${p.name} v${p.version}`, p]));
const tree = read("cargo tree -p vodcrafter -p vodcrafter-cli -e normal --target x86_64-pc-windows-msvc --prefix none --locked");
const parts = new Map();
for (const l of new Set(tree.split("\n").map((l) => l.match(/^(\S+ v\S+)/)?.[1]).filter(Boolean))) {
  const p = byName.get(l);
  if (p?.source) parts.set(`${p.name} ${p.version}`, { licence: p.license ?? "see text", url: p.repository, dir: dirname(p.manifest_path) });
}
const npm = JSON.parse(readFileSync("package-lock.json", "utf8")).packages;
for (const [path, p] of Object.entries(npm)) {
  if (!path || p.dev || p.optional || !existsSync(path)) continue;
  const name = path.replace(/^.*node_modules\//, "");
  parts.set(`${name} ${p.version}`, { licence: p.license ?? "see text", url: `https://www.npmjs.com/package/${name}`, dir: path });
}
const texts = new Map();
for (const [name, p] of parts)
  for (const f of readdirSync(p.dir).filter((f) => /^(licen[sc]e|copying|notice|unlicense)/i.test(f))) {
    let t;
    try {
      t = readFileSync(join(p.dir, f), "utf8").replace(/\r/g, "").trim();
    } catch {
      continue; // a folder of licences
    }
    const k = createHash("sha1").update(t.replace(/\s+/g, " ")).digest("hex");
    texts.set(k, { t, of: [...(texts.get(k)?.of ?? []), name] });
  }
const head = readFileSync("scripts/notices.head.md", "utf8").replace(/\r/g, "").trim();
const list = [...parts].sort((a, b) => a[0].localeCompare(b[0])).map(([n, p]) => `- ${p.url ? `[${n}](${p.url})` : n}: ${p.licence}`);
const full = [...texts.values()].map((x) => `### ${x.of.join(", ")}\n\n\`\`\`\`text\n${x.t}\n\`\`\`\``);
writeFileSync("THIRD_PARTY_NOTICES.md", `${head}\n\n## Libraries in the installed program\n\n${list.join("\n")}\n\n## Licence texts of these libraries\n\n${full.join("\n\n")}\n`);
console.log(`${parts.size} parts, ${texts.size} texts`);
