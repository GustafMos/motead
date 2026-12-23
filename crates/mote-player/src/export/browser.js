// Before every browser script: `run(fn)` opens Chromium, calls fn(page, log, args) and prints the
// result as JSON. MOTE_BROWSER_ARGS adds flags, CHROME names another browser.
async function run(fn) {
  const flags = ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist", ...(process.env.MOTE_BROWSER_ARGS ?? "").split(" ").filter(Boolean)];
  const open = (executablePath) => chromium.launch({ headless: true, args: flags, executablePath });
  let browser;
  try {
    browser = await open(process.env.CHROME);
  } catch (e) {
    browser = await chromium.launch({ headless: true, args: flags, channel: "chrome" }).catch(() => Promise.reject(e));
  }
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    const log = [];
    page.on("console", (m) => log.push(`${m.type()}: ${m.text()}`));
    page.on("pageerror", (e) => log.push(`uncaught: ${e.message}`));
    page.on("response", (r) => r.status() >= 400 && log.push(`error: ${r.status()} ${r.url()}`));
    const result = await fn(page, log, process.argv.slice(2)).catch((e) => ({ failed: String(e), log }));
    console.log(JSON.stringify(result));
  } finally {
    await browser.close();
  }
}
