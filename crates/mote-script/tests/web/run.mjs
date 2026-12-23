// Serves a folder and opens it in headless Chromium: node run.mjs <folder>. Prints one JSON line.
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { extname, join, normalize } from "node:path";

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT ?? "playwright");
const root = process.argv[2];
const types = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".wasm": "application/wasm", ".json": "application/json" };
const server = createServer(async (q, r) => {
  const path = normalize(decodeURIComponent(new URL(q.url, "http://x").pathname));
  try {
    const body = await readFile(join(root, path === "/" ? "index.html" : path));
    r.writeHead(200, { "content-type": types[extname(path)] ?? "text/html" }).end(path === "/" ? body : body);
  } catch {
    r.writeHead(404).end();
  }
}).listen(0, "127.0.0.1");
await new Promise((ok) => server.once("listening", ok));
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const log = [];
  page.on("console", (m) => log.push(m.text()));
  page.on("pageerror", (e) => log.push(String(e)));
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  const result = await page.waitForFunction(() => window.result, null, { timeout: 120000 }).then((h) => h.jsonValue(), (e) => ({ error: String(e) }));
  console.log(JSON.stringify({ ...result, log }));
} finally {
  await browser.close();
  server.close();
}
