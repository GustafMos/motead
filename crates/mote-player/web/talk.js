// Talking to Claude while playing on a claude.ai page. `mote export web --talk` adds it.
// docs/PLAYTEST.md explains it. Only the owner of the page ever sees it: for everybody else, and on
// other hosts, `startTalk` ends without a trace.
//
// Claude is asked by the page itself (capability `sample`), on the owner's account, and gets tools
// that reach the running game. What was said, noted, changed and measured goes into the page's
// database (capability `db`), collection `playtests`, where other Claude sessions read it.

const MODEL = "claude-opus-5-6";
const RULES = `A person is playing a game right now and talks to you from inside it. It is made with the Mote engine, whose node and property names are those of Godot. You are their play partner and you can look into the running game and change it with your tools. Messages may be dictated, so read past odd words.

- Each message ends with a <moment>: what the game was doing. The picture shows what was on the screen. Often they hold the answer.
- When the person reports a bug, a wish, a feeling or bad performance, keep it with the tool "note" before you answer, one note for each thing. Write it so that a developer who was not there can find it: what happened, where, and what you saw in the values. The developers get these notes with the exact numbers of the moment.
- When a value can fix it or try it out, change it at once with "change". Such changes last until the page is loaded again, so also note what should stay. Program code cannot be changed from here: say so in a few words, and note it for the developers.
- Never claim that something changed unless the tool confirmed it. Do not promise when a developer will fix it.
- Do what was meant, not more. If it is unclear, take the likeliest reading and say which.
- You have only a few rounds of tools, so ask for several things at once.
- Answer in the person's language, in one to three short sentences, without markdown, code or lists. It appears as a small note over the game. No greetings.`;

const STYLE = `
:host { all: initial; }
* { box-sizing: border-box; }
.all { position: fixed; inset: 0; pointer-events: none; font: 16px/1.4 system-ui, sans-serif; color: #f3eee2; z-index: 10; }
button, textarea { font: inherit; color: inherit; }
button { min-height: 44px; padding: 0 14px; border: 1px solid #6b6554; border-radius: 6px; background: #2b2920; cursor: pointer; pointer-events: auto; touch-action: manipulation; }
button:hover { background: #3a372b; }
button:disabled { opacity: .5; cursor: default; }
button:focus-visible, textarea:focus-visible { outline: 2px solid #f3b34f; outline-offset: 1px; }
button.main { background: #f3b34f; border-color: #f3b34f; color: #1c1a13; font-weight: 600; }
button.on { background: #b8402c; border-color: #e0674f; color: #fff; }
[hidden] { display: none !important; }
.tab { position: absolute; right: 0; top: 50%; border-radius: 8px 0 0 8px; border-right: 0; background: #1c1a13e6; touch-action: none; user-select: none; -webkit-user-select: none; }
.tab.busy::after, .busy > .state::after { content: ""; display: inline-block; width: 8px; height: 8px; margin-left: 8px; border-radius: 4px; background: #f3b34f; animation: blink 1s infinite alternate; }
@keyframes blink { to { opacity: .2; } }
@media (prefers-reduced-motion: reduce) { .tab.busy::after, .busy > .state::after { animation: none; } }
.panel { position: absolute; right: 12px; bottom: 12px; width: min(420px, calc(100vw - 24px)); max-height: min(620px, calc(100% - 24px)); display: flex; flex-direction: column; gap: 10px; padding: 12px; border: 1px solid #57523f; border-radius: 10px; background: #1c1a13f5; pointer-events: auto; }
/* On a phone the keyboard covers the lower half. */
@media (pointer: coarse) { .panel { bottom: auto; top: 8px; right: 8px; width: min(520px, calc(100vw - 16px)); max-height: min(420px, calc(100% - 16px)); } }
.head { display: flex; align-items: center; gap: 8px; }
.head b { flex: 1; font-weight: 600; }
.lines { flex: 1; min-height: 60px; overflow: auto; overscroll-behavior: contain; display: flex; flex-direction: column; gap: 8px; }
.line { white-space: pre-wrap; overflow-wrap: anywhere; }
.line.you { align-self: flex-end; max-width: 88%; padding: 6px 10px; border-radius: 8px; background: #3a372b; }
.line.note, .line.info, .line.change { font-size: 14px; color: #cfc7b0; }
.line.change { display: flex; align-items: center; gap: 10px; }
.line.change span { flex: 1; }
.row { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
.row .main { flex: 1; }
textarea { width: 100%; height: 66px; padding: 8px 10px; resize: none; border: 1px solid #6b6554; border-radius: 6px; background: #100f0b; font-size: 16px; }
label { display: flex; align-items: center; gap: 6px; min-height: 32px; font-size: 14px; cursor: pointer; }
input { width: 18px; height: 18px; accent-color: #f3b34f; }
.toasts { position: absolute; left: 50%; top: 64px; transform: translateX(-50%); width: min(480px, calc(100vw - 24px)); display: flex; flex-direction: column; gap: 8px; }
.toast { padding: 10px 14px; border-radius: 8px; background: #1c1a13f0; border: 1px solid #57523f; pointer-events: auto; cursor: pointer; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 40vh; overflow: auto; }
`;

const cut = (s, n) => ((s = String(s ?? "")), s.length > n ? s.slice(0, n) + "..." : s);
const middle = (list, at = 0.5) => (list.length ? [...list].sort((a, b) => a - b)[Math.min(list.length - 1, Math.floor(list.length * at))] : 0);
const round = (n) => Math.round(n * 10) / 10;

/**
 * `mote.call` runs an agent command, `state()` tells detail and canvas, `picture()` gives the next frame as a Blob,
 * `probe` gets functions that page.js calls: `frame(between, inside)`, `crash(text)`.
 */
export async function startTalk({ mote, state, picture, probe, config, canvas }) {
  const claude = globalThis.claude;
  if (!claude?.use) return;
  const use = (name) => claude.use(name).catch(() => null);
  const user = await use("user");
  if (!(await user?.isOwner().catch(() => false))) return;

  /** An engine command as text. It can hang when the game has stopped, so it gets a limit. */
  const run = (cmd, params = {}, limit = 8000) => {
    let timer;
    const late = new Promise((_, fail) => (timer = setTimeout(() => fail(new Error("the game did not answer in time")), limit)));
    return Promise.race([mote.call(cmd, params), late]).then((r) => (typeof r === "string" ? r : JSON.stringify(r))).finally(() => clearTimeout(timer));
  };
  const attempt = (cmd, params) => run(cmd, params, 3000).catch((e) => `(${e.message ?? e})`);

  // ---------------------------------------------------------------- the record of this test

  const KEY = `mote-talk:${config.id}`;
  const memory = (f, otherwise) => {
    try { return f(localStorage) ?? otherwise; } catch { return otherwise; }
  };
  const old = memory((s) => JSON.parse(s.getItem(KEY)), {});
  const begun = Date.now();
  // Loading the page again within half an hour goes on with the same test.
  const same = old.test && begun - old.seen < 30 * 60e3;
  const test = same ? old.test : { id: new Date(begun).toISOString().slice(0, 19).replace(/:/g, "-"), started: new Date(begun).toISOString(), game: config.name, version: config.version, lines: [], notes: [], changes: [], errors: [], frames: [], hitches: [] };
  // Changes are gone after loading, so the old ones cannot be taken back any more.
  test.changes.forEach((c) => (c.gone = true));
  (test.loads ??= []).push({ at: new Date(begun).toISOString(), build: config.build });
  test.device = { browser: navigator.userAgent, cores: navigator.hardwareConcurrency ?? 0, memory_gb: navigator.deviceMemory ?? 0, screen: [screen.width, screen.height], density: devicePixelRatio, touch: matchMedia("(pointer: coarse)").matches };
  const time = () => Math.round((Date.now() - Date.parse(test.started)) / 1000);
  const add_ = (list, entry, most) => {
    list.push(entry);
    if (list.length > most) list.splice(0, list.length - most);
    return entry;
  };
  const keep = (...a) => ((dirty = true), add_(...a));

  let db = null, dirty = false, saving = null;
  function remember() {
    memory((s) => s.setItem(KEY, JSON.stringify({ ...memory((s) => JSON.parse(s.getItem(KEY)), {}), test, seen: Date.now() })));
  }
  async function save() {
    if (!dirty) return saving;
    remember();
    if (!db || saving) return saving;
    dirty = false;
    const doc = JSON.parse(JSON.stringify({ ...test, updated: new Date().toISOString() }));
    // A document may have 256 KB. What was said and noted stays; old measurements and moments go.
    const big = () => new Blob([JSON.stringify(doc)]).size > 230e3;
    for (const l of doc.lines) if (big()) delete l.moment;
    if (big()) doc.frames = doc.frames.slice(-60);
    while (big() && doc.lines.length + doc.errors.length > 10) doc.lines.splice(0, doc.lines.length >> 1), doc.errors.splice(0, doc.errors.length >> 1);
    saving = db.doc(`playtests/${test.id}`).set(doc)
      .catch((e) => {
        dirty = true;
        console.warn("the playtest was not saved:", e.code, e.message);
      })
      .finally(() => (saving = null));
    return saving;
  }

  // ---------------------------------------------------------------- measuring

  let window_ = { from: performance.now(), between: [], inside: [] }, lastFrame = 0;
  const recent = [];
  probe.frame = (between, inside) => {
    // Pauses of a hidden page are not hitches.
    if (between > 5000 || document.hidden) return void (window_ = { from: performance.now(), between: [], inside: [] });
    lastFrame = performance.now();
    window_.between.push(between);
    window_.inside.push(inside);
    if (between > 250) add_(test.hitches, { t: time(), ms: Math.round(between), inside: Math.round(inside) }, 100);
    if (performance.now() - window_.from < 10000) return;
    const w = window_, s = state();
    window_ = { from: performance.now(), between: [], inside: [] };
    const row = { t: time(), fps: round((1000 * w.between.length) / w.between.reduce((a, b) => a + b, 0)), between: [round(middle(w.between)), round(middle(w.between, 0.95))], inside: [round(middle(w.inside)), round(middle(w.inside, 0.95))], detail: s.detail, size: s.size.join("x") };
    recent.push(row);
    if (recent.length > 6) recent.shift();
    add_(test.frames, row, 360);
  };
  const speed = () => recent.map((r) => `${r.fps} pictures a second (${r.between[0]} ms between two, 95% below ${r.between[1]}; ${r.inside[0]} of it in the game's own code, 95% below ${r.inside[1]}), detail level ${r.detail} (0 is full), ${r.size}`).slice(-3).join("\n");
  probe.crash = (text) => {
    keep(test.errors, { t: time(), crash: cut(text, 4000) }, 60);
    info("The game stopped with an error. It is in the notes.");
    save();
  };

  let logged = "";
  /** New warnings and errors of the game, and once a minute what the engine measures. */
  async function look() {
    if (document.hidden || performance.now() - lastFrame > 3000) return;
    const log = await attempt("log", { level: "warning", max: 12 });
    if (log !== logged && !/^\(|^nothing$/.test(log)) keep(test.errors, { t: time(), log: cut(log, 3000) }, 60);
    logged = log;
    test.engine = cut(await attempt("perf"), 2000);
    dirty = true;
    save();
  }
  setInterval(look, 60e3);
  setInterval(save, 10e3);
  addEventListener("visibilitychange", () => document.hidden && save());

  // ---------------------------------------------------------------- what is on the screen

  const host = document.createElement("div");
  const root = host.attachShadow({ mode: "open" });
  root.innerHTML = `<style>${STYLE}</style><div class="all">
    <button class="tab" title="Talk to Claude (F1)">Talk</button>
    <div class="toasts" aria-live="polite"></div>
    <section class="panel" aria-label="Talk to Claude" hidden>
      <div class="head"><b class="state">Claude</b><button class="hand" hidden>Hand over notes</button><button class="close">Close</button></div>
      <div class="lines"></div>
      <textarea aria-label="Your message" placeholder="What did you notice?"></textarea>
      <div class="row"><button class="speak" hidden>Speak</button><button class="main send">Send</button></div>
      <div class="row"><label><input type="checkbox" class="stay">Stay paused after sending</label><label class="aloudbox" hidden><input type="checkbox" class="aloud">Read answers aloud</label></div>
    </section></div>`;
  document.body.append(host);
  const $ = (q) => root.querySelector(q);
  const tab = $(".tab"), panel = $(".panel"), text = $("textarea"), lines = $(".lines"), stay = $(".stay"), aloud = $(".aloud"), speak = $(".speak"), hand = $(".hand");
  // The page passes keys, pasted text and touches on to the game; these are not meant for it.
  for (const e of ["keydown", "keyup", "paste", "pointerdown", "pointermove", "pointerup", "wheel", "contextmenu"]) host.addEventListener(e, (e) => e.stopPropagation());

  function add(kind, words, more) {
    const line = document.createElement("div");
    line.className = `line ${kind}`;
    if (more) {
      const s = document.createElement("span");
      s.textContent = words;
      line.append(s, more);
    } else line.textContent = words;
    lines.append(line);
    lines.scrollTop = lines.scrollHeight;
    return line;
  }
  function toast(words, seconds = 6 + words.length / 14) {
    const t = document.createElement("div");
    t.className = "toast";
    t.textContent = words;
    t.addEventListener("click", () => { t.remove(); open(); });
    $(".toasts").append(t);
    while ($(".toasts").children.length > 3) $(".toasts").firstChild.remove();
    if (seconds) setTimeout(() => t.remove(), seconds * 1000);
    return t;
  }
  const info = (words) => (add("info", words), panel.hidden && toast(words));
  for (const l of test.lines.slice(-20)) add(l.who === "you" ? "you" : "claude", l.text);
  if (!test.lines.length) add("info", "Say what you notice: bugs, stutter, wishes. Claude sees the game with you, writes it down, and changes what can be changed right away.");

  // The game stands still while one writes.
  let holding = false;
  async function hold(on) {
    if (on === holding) return;
    holding = on;
    await attempt(on ? "hold" : "run");
  }
  function open() {
    panel.hidden = false;
    tab.hidden = true;
    $(".toasts").replaceChildren(...(shown ? [shown] : []));
    hold(true);
    lines.scrollTop = lines.scrollHeight;
    text.focus({ preventScroll: true });
    offer();
  }
  function close() {
    panel.hidden = true;
    tab.hidden = false;
    hold(false);
    canvas.focus({ preventScroll: true });
  }
  $(".close").addEventListener("click", close);
  $(".send").addEventListener("click", () => send(text.value));
  text.addEventListener("keydown", (e) => {
    if (e.isComposing) return;
    if (e.key === "Escape") close();
    else if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      send(text.value);
    }
  });
  addEventListener("keydown", (e) => {
    if (e.code !== "F1" && !(e.code === "F2" && dictation)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.repeat) return;
    if (e.code === "F2") listen();
    else panel.hidden ? open() : close();
  }, true);

  // The tab can be moved along the edge, because every game has its own things there.
  const place = (y) => (tab.style.top = `${Math.min(92, Math.max(2, y))}%`);
  place(memory((s) => Number(s.getItem(`${KEY}:tab`)) || null, 50));
  let from = null, moved = false;
  tab.addEventListener("pointerdown", (e) => { from = e.clientY; moved = false; tab.setPointerCapture(e.pointerId); });
  tab.addEventListener("pointermove", (e) => {
    if (from === null || (!moved && Math.abs(e.clientY - from) < 8)) return;
    moved = true;
    place((100 * (e.clientY - 22)) / innerHeight);
  });
  tab.addEventListener("pointerup", () => { from = null; if (moved) memory((s) => s.setItem(`${KEY}:tab`, parseFloat(tab.style.top))); });
  tab.addEventListener("click", () => !moved && open());

  // ---------------------------------------------------------------- changes and notes

  function told(change) {
    const undo = document.createElement("button");
    undo.textContent = "Undo";
    undo.addEventListener("click", () => takeBack(change).catch((e) => info(`That could not be taken back: ${e.message ?? e}`)));
    change.line = add("change", change.why, undo);
    if (panel.hidden) toast(change.why);
  }
  const news = [];
  async function takeBack(change) {
    if (change.undone || change.gone) throw new Error("it is already gone");
    await run("set", { changes: change.before });
    change.undone = dirty = true;
    change.line?.querySelector("button")?.remove();
    change.line?.querySelector("span")?.append(" (taken back)");
    news.push(`The change "${change.why}" was taken back.`);
  }
  // `line` is an element and must not be saved.
  const made = (why, entry) => {
    const c = keep(test.changes, { id: test.changes.length + 1, t: time(), why: cut(why, 300), ...entry }, 200);
    Object.defineProperty(c, "line", { writable: true, enumerable: false });
    return c;
  };

  const list = { type: "array", items: { type: "string" } };
  const TOOLS = [
    {
      name: "look",
      description: "Read the running game. `values`: expressions such as `Player.position`, `Game.Ours[0].Health`, `Sun.light_energy`. `inspect`: names of nodes whose properties and script fields you want, which is the way to find out what can be read and changed. `find`: part of a node's name, to list nodes. Returns text for each.",
      inputSchema: { type: "object", properties: { values: list, inspect: list, find: { type: "string" } } },
      async execute({ values = [], inspect = [], find }) {
        // One by one, so that a wrong name does not spoil the others.
        const parts = await Promise.all([
          ...[values].flat().slice(0, 20).map((v) => attempt("eval", { exprs: [String(v)] }).then((r) => `${v}: ${cut(r, 3000)}`)),
          ...[inspect].flat().slice(0, 4).map((n) => attempt("inspect", { node: String(n) }).then((r) => cut(r, 9000))),
          ...(find ? [attempt("find", { name: `*${String(find)}*`, max: 30 })] : []),
        ]);
        return cut(parts.join("\n"), 30000) || "Nothing was asked for.";
      },
    },
    {
      name: "change",
      description: "Set properties and script fields of nodes in the running game at once. `values` is a map from `Node.property` to the new value, such as {\"Sun.light_energy\": 1.5, \"Game._speed\": 2}; only one level of a script field can be set, not parts of lists. A text that starts with = is an expression. `why`: a few words for the player, in their language, such as \"Sun a little weaker\". The player can take it back. Returns old and new values.",
      inputSchema: { type: "object", properties: { values: { type: "object" }, why: { type: "string" } }, required: ["values", "why"] },
      async execute({ values, why }) {
        const names = Object.keys(values ?? {});
        if (!names.length) throw new Error("`values` is empty");
        const now = JSON.parse(await run("eval", { exprs: names, json: true }));
        // One expression is answered with its bare value.
        const before = names.length === 1 ? { [names[0]]: now } : now;
        const result = await run("set", { changes: values });
        const c = made(String(why), { values, before });
        told(c);
        return `${result}\nchange number ${c.id}`;
      },
    },
    {
      name: "undo",
      description: "Take back one of your changes by its number.",
      inputSchema: { type: "object", properties: { number: { type: "integer" } }, required: ["number"] },
      async execute({ number }) {
        const c = test.changes.find((c) => c.id === Number(number));
        if (!c) throw new Error("there is no such change");
        await takeBack(c);
        return "taken back";
      },
    },
    {
      name: "do",
      description: "Call a public method of a node in the running game, with arguments as a list. It cannot be taken back, so use it only for what the player asked for. Returns the result.",
      inputSchema: { type: "object", properties: { node: { type: "string" }, method: { type: "string" }, args: { type: "array" }, why: { type: "string", description: "A few words for the player." } }, required: ["node", "method", "why"] },
      async execute({ node, method, args = [], why }) {
        const result = await run("call", { node: String(node), method: String(method), args });
        made(String(why), { called: `${node}.${method}`, args, gone: true });
        info(String(why));
        return cut(result, 8000);
      },
    },
    {
      name: "problems",
      description: "Newest warnings and errors of the game, and what the engine measures: time per tick and picture, draw calls, triangles, number of nodes.",
      async execute() {
        return `${await attempt("log", { level: "warning", max: 20 })}\n\n${await attempt("perf")}\n\n${speed()}`;
      },
    },
    {
      name: "note",
      description: "Keep something for the developers. `kind`: bug, performance, wish, feeling or decision. `text`: one to three sentences.",
      inputSchema: { type: "object", properties: { kind: { type: "string", enum: ["bug", "performance", "wish", "feeling", "decision"] }, text: { type: "string" } }, required: ["kind", "text"] },
      execute({ kind, text }) {
        const n = keep(test.notes, { id: test.notes.length + 1, t: time(), kind: String(kind), text: cut(text, 1500), message: current }, 200);
        add("note", `Noted (${n.kind}): ${n.text}`);
        test.unsent = (test.unsent ?? 0) + 1;
        offer();
        return `kept as number ${n.id}`;
      },
    },
  ];

  // ---------------------------------------------------------------- the conversation

  let current = 0, waiting = Promise.resolve();
  const turns = test.lines.slice(-10).map((l) => ({ role: l.who === "you" ? "user" : "assistant", content: l.text }));

  async function moment() {
    const values = await Promise.all((config.talk.show ?? []).map((e) => attempt("eval", { exprs: [e] }).then((r) => `${e}: ${cut(r, 1500)}`)));
    return [await attempt("status"), ...values, speed(), ...news.splice(0)].filter(Boolean).join("\n");
  }
  const WHY = {
    not_granted: "You have not allowed this page to ask Claude, so nobody answers. Your words are written down all the same. Load the page again to be asked once more.",
    rate_limited: "Claude has to take a break because of your usage limit. Your words are written down.",
    session_expired: "You are signed out of claude.ai. Sign in and load the page again.",
    refused: "Claude did not want to answer that one. Your words are written down.",
  };

  function send(words) {
    words = words.trim();
    if (!words) return;
    text.value = "";
    add("you", words);
    const line = keep(test.lines, { t: time(), who: "you", text: cut(words, 4000) }, 300);
    // The picture and the numbers belong to this moment, also when the answer to an earlier message is still coming.
    const now = Promise.all([moment(), picture().catch(() => null)]);
    if (!stay.checked || panel.hidden) now.then(close);
    waiting = waiting.then(() => answer(words, line, now)).catch((e) => console.error(e));
  }

  async function answer(words, line, now) {
    const [where, shot] = await now;
    line.moment = cut(where, 3000);
    line.id = current = (test.count = (test.count ?? 0) + 1);
    dirty = true;
    save();
    if (!sample) return info("Claude cannot answer here, but what you said is written down.");
    panel.classList.add("busy");
    tab.classList.add("busy");
    const bubble = add("claude", "Thinking...");
    try {
      const input = [
        { role: "user", content: `${RULES}\n\nAbout this game:\n${config.talk.guide ?? ""}` },
        ...turns.slice(-12),
        { role: "user", content: `${words}\n\n<moment>\n${where}\n</moment>` },
      ];
      const { text: said } = await sample(input, { model: MODEL, modelTier: "complex", effort: "low", tools: TOOLS, ...(shot && images ? { images: shot } : {}), onText: ({ text }) => { bubble.textContent = text; lines.scrollTop = lines.scrollHeight; } });
      // With tools the text of all rounds comes together; the last part is the answer.
      const last = said.trim().split(/\n\s*\n/).pop();
      bubble.textContent = last;
      // Below the changes and notes that came with it.
      lines.append(bubble);
      lines.scrollTop = lines.scrollHeight;
      turns.push({ role: "user", content: words }, { role: "assistant", content: last });
      keep(test.lines, { t: time(), who: "claude", text: cut(last, 4000) }, 300);
      if (panel.hidden) toast(last);
      if (aloud.checked) voice?.speak(last).catch(() => {});
    } catch (e) {
      const why = WHY[e?.code] ?? "Claude could not answer just now. Your words are written down.";
      bubble.textContent = why;
      keep(test.errors, { t: time(), claude: `${e?.code ?? ""} ${e?.message ?? e}` }, 60);
      if (panel.hidden) toast(why);
    } finally {
      panel.classList.remove("busy");
      tab.classList.remove("busy");
      save();
    }
  }

  // ---------------------------------------------------------------- the voice

  let heard = "", shown = null, quiet = 0, listening = false;
  /** Start listening, or send what was heard. A pause in speaking sends it too. */
  function listen() {
    if (listening) return void dictation.stop();
    heard = "";
    voice?.stop?.();
    // Straight from the click, or the browser refuses.
    dictation.start().catch((e) => {
      if (e.code === "not_granted" || e.code === "unavailable") speak.hidden = true;
      if (!["stopped", "dismissed"].includes(e.code)) info("The microphone is not available here. Please type instead.");
    });
  }
  function hear(partial) {
    const words = (heard + partial).trim();
    if (panel.hidden) {
      shown ??= toast("", 0);
      shown.textContent = words || "Listening...";
    } else text.value = words;
    clearTimeout(quiet);
    if (words) quiet = setTimeout(() => dictation.stop(), 2000);
  }

  // Everything that Claude's page offers comes when it is ready; none of it is certain.
  let sample = null, images = false, dictation = null, voice = null, comments = null;
  use("sample").then(async (s) => {
    sample = s;
    images = !!(await s?.limits().catch(() => null))?.images;
  });
  use("tts").then((v) => { voice = v; $(".aloudbox").hidden = !v; });
  aloud.checked = memory((s) => s.getItem(`${KEY}:aloud`) === "1", false);
  aloud.addEventListener("change", () => memory((s) => s.setItem(`${KEY}:aloud`, aloud.checked ? "1" : "0")));
  use("dictation").then((d) => {
    speak.hidden = false;
    if (!(dictation = d)) {
      // Firefox, Safari and phones: the page gets no words from the microphone, but every system can dictate into a field.
      const how = matchMedia("(pointer: coarse)").matches ? "Tap the microphone on your keyboard and speak."
        : /Win/.test(navigator.platform) ? "Press the Windows key and H, then speak."
        : /Mac/.test(navigator.platform) ? "Press the microphone key, or Control twice, then speak."
        : "This browser has no speech input. Chrome and Edge do.";
      return void speak.addEventListener("click", () => {
        text.placeholder = `${how} Then send it.`;
        text.focus({ preventScroll: true });
      });
    }
    speak.title = "F2";
    speak.addEventListener("click", listen);
    d.onPartial(({ text }) => hear(text));
    d.onFinal(({ text }) => { heard += text; hear(""); });
    d.onState(({ state }) => {
      listening = state !== "idle";
      speak.classList.toggle("on", listening);
      speak.textContent = listening ? "Send" : "Speak";
      if (state === "listening") hear("");
      if (listening) return;
      clearTimeout(quiet);
      shown?.remove();
      shown = null;
      const words = heard;
      heard = "";
      if (words.trim()) send(words);
    });
  });

  // ---------------------------------------------------------------- the developers

  /** A comment on the page wakes the Claude session that builds the game. The page may be public, so it says no more than where to look. */
  async function offer() {
    hand.hidden = !test.unsent || (await comments?.canSendToClaude().catch(() => "")) !== "available";
    hand.textContent = `Hand over ${test.unsent} ${test.unsent === 1 ? "note" : "notes"}`;
  }
  use("comments").then((c) => { comments = c; offer(); });
  let anchor = null;
  hand.addEventListener("click", async () => {
    hand.disabled = true;
    try {
      await save();
      const words = `New notes from a playtest are in the page's database: playtests/${test.id}`;
      const target = test.thread ? { threadId: test.thread, text: words } : { anchor: (anchor ??= await comments.anchorFor(canvas)), text: words };
      test.thread = (await comments.sendToClaude(target)).threadId;
      test.unsent = 0;
      dirty = true;
      info("The notes are with the developers.");
    } catch (e) {
      info(e?.code === "consent_required" ? "Nothing was handed over, because the page may not comment for you. The notes are still saved." : "That did not work just now. The notes are saved, so nothing is lost.");
    }
    hand.disabled = false;
    offer();
  });

  use("db").then((d) => {
    db = d;
    if (!d) return;
    save();
    // Answers from the developers: documents with `text` and `at` (milliseconds) in `answers`.
    d.collection("answers").onSnapshot((snap) => {
      const seen = memory((s) => Number(s.getItem(`${KEY}:answers`)) || 0, 0);
      const fresh = snap.docs.map((x) => x.data()).filter((x) => x && Number(x.at) > seen && x.text).sort((a, b) => a.at - b.at);
      if (!fresh.length) return;
      memory((s) => s.setItem(`${KEY}:answers`, fresh.at(-1).at));
      fresh.slice(-3).forEach((x) => info(`From the developers: ${cut(x.text, 600)}`));
    }, (e) => console.warn("no answers from the developers:", e.code));
  });
}
