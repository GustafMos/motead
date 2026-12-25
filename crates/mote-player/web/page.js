// The page around a Mote game: loads it, passes input on and keeps the frames going. The engine
// itself is mote_player.js, made from crates/mote-player/src/web.rs.
// Everything is found relative to this file, so a game works in any folder of any static host.

import { startScripts, connectEngine } from "./mote-script.js";

const config = JSON.parse(document.getElementById("mote-config").textContent);
const canvas = document.getElementById("game");
const typing = document.getElementById("typing");
const at = (file) => new URL(`${file}?v=${config.builds[file] ?? config.build}`, import.meta.url);
const query = new URLSearchParams(location.search);

// ---------------------------------------------------------------- messages

const box = document.getElementById("message");
function show(title, text, action) {
  box.replaceChildren();
  const add = (tag, text) => box.appendChild(Object.assign(document.createElement(tag), { textContent: text }));
  add("h1", title);
  if (text) add("p", text);
  if (action) add("button", action[0]).addEventListener("click", action[1]);
  box.hidden = false;
}

let crash = null;
/** Filled by talk.js, which wants to know how the game runs. */
const probe = {};
globalThis.__moteCrash = (text, replay) => {
  crash = { text, replay };
  probe.crash?.(text);
  try {
    localStorage.setItem(`mote-crash:${config.id}`, JSON.stringify({ time: new Date().toISOString(), text, replay: replay.length < 2e6 ? replay : "" }));
  } catch {} // Private windows have no storage.
};
function failed(e) {
  console.error(e);
  const save = () => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([JSON.stringify(crash)], { type: "application/json" }));
    a.download = "crash-report.json";
    a.click();
  };
  show("The game has stopped", crash ? "An error in the game." : String(e?.message ?? e), crash ? ["Save report", save] : ["Try again", () => location.reload()]);
}

// ---------------------------------------------------------------- saved games

/** All of them in memory, because the engine cannot wait; changes go to IndexedDB in order. */
async function openStore() {
  const files = new Map(), problems = [];
  let db = null;
  const problem = (what, e) => problems.push(`${what}: ${e?.message ?? e}`);
  try {
    db = await new Promise((done, fail) => {
      const r = indexedDB.open(`mote:${config.id}`, 1);
      r.onupgradeneeded = () => r.result.createObjectStore("files");
      r.onsuccess = () => done(r.result);
      r.onerror = () => fail(r.error);
      r.onblocked = () => fail(new Error("in use"));
    });
    await new Promise((done, fail) => {
      const r = db.transaction("files").objectStore("files").openCursor();
      r.onsuccess = () => {
        if (!r.result) return done();
        files.set(r.result.key, new Uint8Array(r.result.value));
        r.result.continue();
      };
      r.onerror = () => fail(r.error);
    });
  } catch (e) {
    problem("this browser keeps no saved games", e); // Private windows.
  }
  const change = (what, f) => {
    if (!db) return;
    try {
      const t = db.transaction("files", "readwrite");
      f(t.objectStore("files"));
      t.onerror = t.onabort = () => problem(`${what} was not saved`, t.error);
    } catch (e) {
      problem(`${what} was not saved`, e);
    }
  };
  return {
    names: () => [...files.keys()],
    get: (name) => files.get(name),
    put(name, data) {
      // Without this, browsers may delete the data when the disk is full.
      if (!files.size) navigator.storage?.persist?.().catch(() => {});
      files.set(name, data);
      change(name, (s) => s.put(data, name));
    },
    remove(name) {
      files.delete(name);
      change(name, (s) => s.delete(name));
    },
    problems: () => problems.splice(0),
  };
}

// ---------------------------------------------------------------- loading

/** Fetch with progress. Sizes come from the export, because hosts compress. */
let loaded = 0;
const total = config.sizes.wasm + config.sizes.pack;
async function load(file, type) {
  const r = await fetch(at(file));
  if (!r.ok) throw new Error(`${file} could not be loaded (${r.status}).`);
  const bar = document.getElementById("bar");
  const count = new TransformStream({
    transform(chunk, out) {
      loaded += chunk.byteLength;
      bar.style.width = `${Math.min(100, (100 * loaded) / total)}%`;
      out.enqueue(chunk);
    },
  });
  return new Response(r.body.pipeThrough(count), { headers: { "content-type": type } });
}

async function open() {
  if (location.protocol === "file:") throw new Error("Browsers load games only from a web server. Upload this folder, or run a local server in it.");
  const scripted = query.has("mote-scripted") ? await (await fetch(query.get("mote-scripted"))).text() : "";
  const player = await import(at("mote_player.js"));
  // Errors of one part must not wait for the others.
  const [engine, packs] = await Promise.all([
    player.default({ module_or_path: load("mote_player_bg.wasm", "application/wasm") }),
    Promise.all(config.packs.map((p) => load(p, "application/octet-stream").then((r) => r.arrayBuffer()))),
    config.scripts && startScripts(new URL("./_framework/dotnet.js", import.meta.url).href),
    openStore().then((s) => (globalThis.__moteStore = s)),
  ]);
  if (config.scripts) connectEngine(engine);
  fit();
  const page = await player.start(canvas, config.packs, packs.map((p) => new Uint8Array(p)), config.scripts, scripted, config.talk ? 0 : 64);
  document.getElementById("loading").remove();
  play(page, scripted !== "");
}

/** Match the canvas to its place on the screen, pixel by pixel. */
function fit(entry) {
  const px = entry?.devicePixelContentBoxSize?.[0];
  const r = canvas.getBoundingClientRect();
  const w = Math.max(1, px ? px.inlineSize : Math.round(r.width * devicePixelRatio));
  const h = Math.max(1, px ? px.blockSize : Math.round(r.height * devicePixelRatio));
  if (canvas.width === w && canvas.height === h) return false;
  canvas.width = w;
  canvas.height = h;
  return true;
}

// ---------------------------------------------------------------- playing

/** Always in the hidden input that receives typed text. */
const GUARD = "\u200b";

function play(page, scripted) {
  let running = true, busy = false, last = performance.now(), work = 0, cursor = "", wantsText = false, wantsLock = false;

  // The engine cannot be entered while one of its waiting calls runs, nor after an error.
  const ready = () => running && !busy;
  const size = () => to.resize(canvas.width, canvas.height, canvas.width / Math.max(1, canvas.getBoundingClientRect().width));
  const to = {};
  for (const f of ["key", "text", "mouse", "button", "push", "touch", "wheel", "pad", "release_all", "suspend_sound", "resize", "leave"]) to[f] = (...a) => ready() && page[f](...a);

  // The last moment a page is sure to get, on phones too.
  addEventListener("visibilitychange", () => document.hidden && !scripted && to.leave());

  if (scripted) {
    // The recording was made at the design size.
    canvas.style.cssText = `width:${config.size[0] / devicePixelRatio}px;height:${config.size[1] / devicePixelRatio}px`;
  }
  const resized = (entries) => fit(entries?.[0]) && size();
  const observer = new ResizeObserver(resized);
  try {
    observer.observe(canvas, { box: "device-pixel-content-box" });
  } catch {
    observer.observe(canvas); // Safari
    matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener("change", () => resized());
  }

  // Phones take the graphics of a page away when memory is short, and may give them back.
  let taken = false, given = false;
  canvas.addEventListener("webglcontextlost", (e) => {
    e.preventDefault(); // Without this they never come back.
    taken = busy = true;
    setTimeout(() => taken && running && failed(new Error("The device ran short of graphics memory.")), 8000);
  });
  canvas.addEventListener("webglcontextrestored", () => {
    taken = busy = false;
    given = true;
    box.hidden = true;
    if (detail < 4) page.set_detail((detail = 4));
  });

  // Draw less where frames take too long. Phones begin lower, because the first seconds decide.
  // Coarser pixels only help when drawing them is what takes the time. A processor that is busy with
  // the game leaves them alone. When there is time again the picture gets better, but one that turned
  // out too slow is tried again only after a while, each time a longer one.
  let detail = !scripted && matchMedia("(pointer: coarse)").matches ? 3 : 0;
  page.set_detail(detail);
  size();
  const ROUGHEST = 3;
  let times = [], works = [], easy = 0, patience = 4, raised = false;
  const median = (list) => list.sort((a, b) => a - b)[list.length >> 1];
  function pace(took, work) {
    if (scripted || document.hidden || took > 3000) return void (times = works = [], easy = 0);
    times = [...times, took];
    works = [...works, work];
    // A second and a half, but at least a few frames.
    if (times.length < 12 || times.reduce((a, b) => a + b) < 1500) return;
    const [middle, busy] = [median(times), median(works)];
    times = works = [];
    if (middle > 40) {
      easy = 0;
      if (busy > middle * 0.6 || detail >= ROUGHEST || !page.set_detail(detail + 1)) return;
      detail++;
      if (raised) patience = Math.min(patience * 3, 200);
      raised = false;
    } else if (middle < 24 && detail > 0 && ++easy >= patience) {
      easy = 0;
      raised = true;
      page.set_detail(--detail);
    }
  }

  let shown = performance.now();
  function frame(now) {
    if (!running) return;
    requestAnimationFrame(frame);
    if (busy) return;
    try {
      if (given || page.lost()) {
        given = false;
        busy = true;
        page.recover().catch(failed).finally(() => {
          busy = false;
          // Meanwhile keys were let go and the page may have another size.
          to.release_all();
          size();
        });
        return;
      }
      pads();
      pace(now - last, work);
      const start = performance.now();
      const more = page.frame(Math.max(0, now - last) / 1000);
      work = performance.now() - start;
      last = now;
      dress();
      for (const f of after.splice(0)) f();
      probe.frame?.(now - shown, work);
      shown = now;
      if (!more) end();
    } catch (e) {
      running = false;
      sound.stop();
      failed(e);
    }
  }

  async function end() {
    page.leave();
    running = false;
    busy = true;
    sound.stop();
    document.exitPointerLock?.();
    globalThis.__moteReport = await page.report();
    busy = false;
    show(config.name, "The game has ended.", ["Play again", () => location.reload()]);
  }

  /** Bring pointer and keyboard in line with what the game wants. */
  function dress() {
    const c = page.cursor();
    if (c !== cursor) canvas.style.cursor = cursor = c;
    const t = page.wants_text();
    if (t !== wantsText) {
      wantsText = t;
      typing.value = GUARD;
      (t ? typing : canvas).focus({ preventScroll: true });
    }
    const lock = page.captured();
    if (lock !== wantsLock) {
      wantsLock = lock;
      if (lock) grab();
      else document.exitPointerLock?.();
    }
    const copied = page.take_copied();
    if (copied) navigator.clipboard?.writeText(copied).catch(() => {});
  }
  /** Browsers allow this only shortly after a click; the next click tries again. */
  const grab = () => document.pointerLockElement !== canvas && canvas.requestPointerLock?.()?.catch?.(() => {});

  // -------------------------------------------------------------- keys and text

  // Left to the browser: reload, developer tools, full screen, and everything with a modifier.
  const free = (e) => /^F\d+$/.test(e.code) || e.ctrlKey || e.metaKey || e.altKey;
  addEventListener("keydown", (e) => {
    sound.start();
    if (e.altKey && e.code === "Enter") {
      if (document.fullscreenElement) document.exitFullscreen();
      else document.documentElement.requestFullscreen?.();
      return e.preventDefault();
    }
    // Keys of an input method are not meant for the game.
    if (e.isComposing) return;
    if (!e.repeat) to.key(e.code, true);
    const writes = document.activeElement === typing && (e.key.length === 1 || e.key === "Process" || e.key === "Unidentified");
    if (!free(e) && !writes) e.preventDefault();
  });
  addEventListener("keyup", (e) => {
    to.key(e.code, false);
    // macOS sends no keyup for keys released while Cmd is down.
    if (e.key === "Meta") to.release_all();
  });
  const typed = () => {
    to.text(typing.value.replace(GUARD, ""));
    typing.value = GUARD;
  };
  // On-screen keyboards name no key; the guard character gives them something to delete.
  typing.addEventListener("beforeinput", (e) => {
    if (e.inputType !== "deleteContentBackward" || e.isComposing) return;
    e.preventDefault();
    to.key("Backspace", true);
    to.key("Backspace", false);
  });
  typing.addEventListener("input", (e) => e.isComposing || typed());
  typing.addEventListener("compositionend", typed);
  addEventListener("paste", (e) => {
    e.preventDefault();
    to.text(e.clipboardData.getData("text"));
  });

  // -------------------------------------------------------------- pointers

  const place = (e) => {
    const r = canvas.getBoundingClientRect();
    return [((e.clientX - r.left) * canvas.width) / r.width, ((e.clientY - r.top) * canvas.height) / r.height];
  };
  const isMouse = (e) => e.pointerType === "mouse";
  canvas.addEventListener("pointerdown", (e) => {
    sound.start();
    if (document.activeElement !== typing) canvas.focus({ preventScroll: true });
    e.preventDefault();
    if (!isMouse(e)) return to.touch(e.pointerId, ...place(e), 0);
    if (wantsLock) grab();
    if (document.pointerLockElement !== canvas) {
      canvas.setPointerCapture(e.pointerId);
      to.mouse(...place(e));
    }
    to.button(e.button, true);
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!isMouse(e)) return e.pressure > 0 && to.touch(e.pointerId, ...place(e), 1);
    if (document.pointerLockElement === canvas) return to.push(e.movementX, e.movementY);
    to.mouse(...place(e));
    // While one button is down, others arrive as moves.
    if (e.button > 0) to.button(e.button, (e.buttons & (e.button === 1 ? 4 : 2)) !== 0);
  });
  canvas.addEventListener("pointerup", (e) => {
    sound.start();
    if (isMouse(e)) to.button(e.button, false);
    else to.touch(e.pointerId, ...place(e), 2);
  });
  canvas.addEventListener("pointercancel", (e) => (isMouse(e) ? to.release_all() : to.touch(e.pointerId, ...place(e), 2)));
  canvas.addEventListener("contextmenu", (e) => e.preventDefault());
  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    const step = e.deltaMode === 0 ? 100 : e.deltaMode === 1 ? 3 : 1;
    to.wheel(-e.deltaX / step, -e.deltaY / step);
  }, { passive: false });

  // -------------------------------------------------------------- gamepads

  const plugged = new Set();
  function pads() {
    if (!document.hasFocus()) return;
    const seen = new Set();
    for (const p of navigator.getGamepads?.() ?? []) {
      if (!p?.connected) continue;
      seen.add(p.index);
      const values = new Float32Array(20);
      for (let i = 0; i < 16; i++) values[i] = p.buttons[i]?.value ?? 0;
      for (let i = 0; i < 4; i++) values[16 + i] = p.axes[i] ?? 0;
      to.pad(p.index, values);
    }
    for (const i of plugged) if (!seen.has(i)) to.pad(i, new Float32Array(0));
    plugged.clear();
    seen.forEach((i) => plugged.add(i));
  }

  // -------------------------------------------------------------- focus and visibility

  addEventListener("blur", () => to.release_all());
  document.addEventListener("visibilitychange", () => {
    to.release_all();
    to.suspend_sound(document.hidden);
    sound.pause(document.hidden);
  });

  const sound = makeSound(page, ready);

  // -------------------------------------------------------------- development

  const after = [];
  if (page.call) {
    const next = () => new Promise((done) => after.push(done));
    const mote = {
      /** Run an agent command, as `mote call` does: `await mote.call("tree", {})`. */
      async call(cmd, params = {}) {
        const start = performance.now();
        for (;;) {
          while (busy) await new Promise((done) => setTimeout(done, 20));
          const r = JSON.parse(page.call(cmd, JSON.stringify(params), (performance.now() - start) / 1000));
          if (!r.pending) return r.body;
          await next();
        }
      },
      /** The current picture as a data URL. */
      screenshot: () => new Promise((done) => after.push(() => done(canvas.toDataURL("image/png")))),
    };
    if (!config.talk) globalThis.mote = mote;
    else if (!scripted) {
      const picture = () => new Promise((done) => after.push(() => canvas.toBlob(done, "image/jpeg", 0.8)));
      import(at("talk.js")).then((t) => t.startTalk({ mote, picture, probe, config, canvas, state: () => globalThis.__moteState() })).catch((e) => console.warn("no talk:", e));
    }
  }
  globalThis.__moteState = () => ({ sound: sound.state(), locked: document.pointerLockElement === canvas, size: [canvas.width, canvas.height], detail });

  canvas.focus({ preventScroll: true });
  requestAnimationFrame((now) => {
    last = now;
    frame(now);
  });
}

// ---------------------------------------------------------------- sound

/**
 * The mixer runs in the engine on this thread; the worklet plays what it is sent and asks for
 * more. That needs no shared memory, so no special headers from the host.
 */
function makeSound(page, ready) {
  const AHEAD = 4096, BLOCK = 1024;
  let context = null, played = 0;
  const samples = (n) => (ready() ? page.sound(context.sampleRate, n) : new Float32Array(2 * n));
  async function connect() {
    if (context.audioWorklet) {
      await context.audioWorklet.addModule(at("sound.js"));
      const node = new AudioWorkletNode(context, "mote-sound", { numberOfInputs: 0, outputChannelCount: [2] });
      node.port.onmessage = ({ data: queued }) => {
        played += BLOCK;
        for (let n = queued; n < AHEAD; n += BLOCK) {
          const s = samples(BLOCK);
          node.port.postMessage(s, [s.buffer]);
        }
      };
      node.connect(context.destination);
    } else {
      // Pages without https have no worklets.
      const node = context.createScriptProcessor(2048, 0, 2);
      node.onaudioprocess = ({ outputBuffer: o }) => {
        const s = samples(o.length);
        played += o.length;
        o.copyToChannel(s.subarray(0, o.length), 0);
        o.copyToChannel(s.subarray(o.length), 1);
      };
      node.connect(context.destination);
      page.node = node; // Chrome forgets nodes that nobody holds.
    }
  }
  return {
    /** Browsers allow sound only after a click or key. */
    start() {
      if (context?.state === "running") return;
      if (!context) {
        const Context = globalThis.AudioContext ?? globalThis.webkitAudioContext;
        if (!Context) return;
        context = new Context({ latencyHint: "interactive" });
        connect().catch((e) => console.warn("no sound:", e));
      }
      context.resume().catch(() => {});
    },
    pause(on) {
      if (on) context?.suspend();
      else context?.resume().catch(() => {});
    },
    stop() {
      context?.close();
    },
    state: () => ({ context: context?.state ?? "none", played }),
  };
}

open().catch(failed);
