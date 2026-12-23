// Joins two wasm modules on one page: the engine (Rust) and the game scripts (.NET). They have
// separate memories, so every payload is copied; mote-script/src/ops.rs describes the calls.
//
//   import { startScripts, connectEngine } from "./mote-script.js";
//   await startScripts();                       // loads ./_framework/dotnet.js
//   const engine = await init();                // the engine's module; it imports script_dispatch
//   connectEngine(engine);                      // its exports; before the engine starts the game
//
// Calls nest: the engine calls a script, which calls the engine, which calls a script. Buffers
// are therefore taken from a stack in each memory.

/** One side: how to get at its bytes, and a stack of buffers in its memory. */
class Side {
  constructor(bytes, alloc, free) {
    Object.assign(this, { bytes, alloc, free, size: 1 << 18, top: 0 });
    this.base = alloc(this.size);
  }
  /** Space for n bytes; give the mark back to `leave`. */
  enter(n) {
    n = (n + 15) & ~15;
    if (this.top + n > this.size) {
      const p = this.alloc(n);
      return { p, mark: this.top, own: n };
    }
    const mark = this.top;
    this.top += n;
    return { p: this.base + mark, mark, own: 0 };
  }
  leave(b) {
    this.top = b.mark;
    if (b.own) this.free(b.p, b.own);
  }
}

let engine = null, engineCall = null, scripts = null, scriptCall = null;

/** Call `fn` of `to` with a payload that lies in `from`, and copy the answer back. */
function pass(from, to, fn, op, input, len, out, cap) {
  const a = to.enter(len), b = to.enter(cap);
  try {
    if (len > 0) to.bytes().set(from.bytes().subarray(input, input + len), a.p);
    const n = fn(op, a.p, len, b.p, cap);
    // Both memories may have grown meanwhile, which replaces their views.
    if (n > 0) from.bytes().set(to.bytes().subarray(b.p, b.p + n), out);
    return n;
  } finally {
    to.leave(b);
    to.leave(a);
  }
}

/** The engine's import. */
export function script_dispatch(op, input, len, out, cap) {
  if (!scripts) throw new Error("startScripts() must finish before the game starts");
  return pass(engine, scripts, scriptCall, op, input, len, out, cap);
}

/** Load .NET and the game assembly. `url` is where `publish_web` put dotnet.js. */
export async function startScripts(url = "./_framework/dotnet.js") {
  const { dotnet } = await import(new URL(url, document.baseURI).href);
  const net = await dotnet.create();
  net.setModuleImports("mote", {
    engineCall: (op, input, len, out, cap) => {
      if (!engine) throw new Error("connectEngine() was not called");
      return pass(scripts, engine, engineCall, op, input, len, out, cap);
    },
  });
  const game = (await net.getAssemblyExports(net.getConfig().mainAssemblyName)).Mote.Generated.BrowserExports;
  game.Start();
  scriptCall = game.Dispatch;
  scripts = new Side(() => net.localHeapViewU8(), game.Alloc, game.Free);
}

/** Give the exports of the engine's module, which contain its memory. */
export function connectEngine(exports) {
  let view = new Uint8Array(exports.memory.buffer);
  const bytes = () => (view.buffer === exports.memory.buffer ? view : (view = new Uint8Array(exports.memory.buffer)));
  engineCall = exports.mote_engine_call;
  engine = new Side(bytes, exports.mote_script_alloc, exports.mote_script_free);
}
