// Drives the interface in Edge against `vodcrafter-cli serve`.
// Usage: node scripts/shot.mjs <address> <out-dir> <steps.mjs>   (steps export default async ({page, shot, open}))
import { mkdirSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright-core";

const [address, out, steps] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
// "cdp:9333" attaches to the desktop app started with that remote debugging port.
const cdp = address.match(/^cdp:(\d+)$/)?.[1];
const browser = cdp ? await chromium.connectOverCDP(`http://127.0.0.1:${cdp}`) : await chromium.launch({ channel: "msedge", args: ["--enable-unsafe-webgpu", "--enable-gpu", "--ignore-gpu-blocklist", "--autoplay-policy=no-user-gesture-required"] });
const page = cdp ? browser.contexts()[0].pages()[0] : await browser.newPage({ viewport: { width: 1600, height: 950 } });
const problems = [];
page.on("console", (m) => ["error", "warning"].includes(m.type()) && problems.push(`${m.type()}: ${m.text()}`));
page.on("pageerror", (e) => problems.push(`exception: ${e.stack ?? e.message}`));
page.on("response", (r) => r.status() >= 400 && problems.push(`${r.status()} ${r.url().replace(/k=\w+/, "k=…")}`));
if (!cdp) await page.goto(address);
await page.waitForSelector("nav, header, h1");
const open = async (hash) => {
  await page.evaluate((h) => (location.hash = h), hash);
  await page.waitForTimeout(1200);
};
const shot = (name) => page.screenshot({ path: `${out}/${name}.png` });
try {
  await (await import(pathToFileURL(steps).href)).default({ page, shot, open });
} catch (e) {
  problems.push(`step failed: ${e.message}`);
  await shot("failed");
}
await browser.close();
console.log(problems.length ? [...new Set(problems)].slice(0, 30).join("\n") : "no problems");
