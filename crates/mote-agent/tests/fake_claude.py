#!/usr/bin/env python3
"""Stands in for the `claude` program: same arguments, same JSON lines, canned behaviour."""
import json, os, sys, time, urllib.request

args = sys.argv[1:]
def option(name):
    return args[args.index(name) + 1] if name in args else None
def say(**o):
    print(json.dumps(o), flush=True)

here = os.path.dirname(os.path.abspath(sys.argv[0]))
with open(os.path.join(here, "starts.jsonl"), "a") as f:
    f.write(json.dumps({"args": args, "cwd": os.getcwd(), "pid": os.getpid()}) + "\n")
if args[:2] == ["auth", "login"]:
    # The player signs in when the file `may_sign_in` is there.
    if not os.path.exists(os.path.join(here, "may_sign_in")):
        sys.exit(1)
    os.remove(os.path.join(here, "logged_out"))
    sys.exit()
server = json.load(open(option("--mcp-config")))["mcpServers"]["mote"]
session = option("--resume") or "session-1"

def tool(name, **input):
    say(type="assistant", message={"role": "assistant", "content": [{"type": "tool_use", "id": "t", "name": name, "input": input}]}, parent_tool_use_id=None)
def mote(name, **input):
    tool("mcp__mote__" + name, **input)
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": input}}).encode()
    r = urllib.request.Request(server["url"], body, {"Content-Type": "application/json", "Accept": "application/json, text/event-stream", **server["headers"]})
    r = json.load(urllib.request.build_opener(urllib.request.ProxyHandler({})).open(r))["result"]
    if r["isError"]:
        sys.exit("tool failed: " + r["content"][0]["text"])
    return r["content"][0]["text"]
def edit(file, old, new):
    tool("Edit", file_path=os.path.join(os.getcwd(), file), old_string=old, new_string=new)
    text = open(file).read()
    assert old in text, (file, old)
    open(file, "w").write(text.replace(old, new))
def done(text, **more):
    for i in range(0, len(text), 9):
        say(type="stream_event", event={"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text[i:i + 9]}}, parent_tool_use_id=None)
    say(type="assistant", message={"role": "assistant", "content": [{"type": "text", "text": text}]}, parent_tool_use_id=None)
    say(type="result", subtype="success", is_error=False, result=text, queued_turn_count=0, **more)

for line in sys.stdin:
    m = json.loads(line)
    if os.path.exists(os.path.join(here, "logged_out")) and open(os.path.join(here, "logged_out")).read():
        # A login that ran out while the program was running: only words, and it stays.
        say(type="system", subtype="init", session_id=session, tools=[])
        say(type="result", subtype="success", is_error=True, result=open(os.path.join(here, "logged_out")).read(), queued_turn_count=0)
        continue
    if os.path.exists(os.path.join(here, "logged_out")):
        say(type="system", subtype="init", session_id=session, tools=[])
        say(type="assistant", message={"role": "assistant", "content": [{"type": "text", "text": "Not logged in"}]}, parent_tool_use_id=None, error="authentication_failed")
        say(type="result", subtype="success", is_error=True, api_error="no_credential", result="Not logged in · Please run /login", queued_turn_count=0)
        sys.exit(1)
    if m["type"] == "control_request":
        say(type="control_response", response={"subtype": "success", "request_id": m["request_id"]})
        say(type="result", subtype="error_during_execution", is_error=True, errors=["interrupted"])
        continue
    say(type="system", subtype="init", session_id=session, tools=[])
    content = m["message"]["content"]
    text = content[0]["text"]
    with open(os.path.join(here, "heard.jsonl"), "a") as f:
        f.write(json.dumps({"text": text, "pictures": sum(c["type"] == "image" for c in content)}) + "\n")
    first = text.split("\n")[1]
    if "closed the game" in first:
        done("The jump was too low for the gap. It is higher now, and running is faster.")
    elif "higher" in first:
        edit("Player.cs", "_jumpPower = 420", "_jumpPower = 520")
        mote("playtest", op="note", kind="wish", text="Jumps should reach the high platform.")
        done("Your jump is a good deal higher now. Try the gap again.")
    elif "faster" in first:
        mote("edit", op="set", changes={"Player.speed": 330})
        done("You run faster now.")
    elif "break" in first:
        edit("Player.cs", "MoveAndSlide();", "MoveAndSlid();")
        done("Done.")
    elif text.startswith("<game>") and "do not compile" in text:
        edit("Player.cs", "MoveAndSlid();", "MoveAndSlide();")
        done("That had a typing mistake; it is fixed.")
    elif "crash" in first and not option("--resume"):
        sys.exit("internal error: fell over")
    elif "crash" in first:
        done("I am back.")
    elif "think long" in first:
        say(type="stream_event", event={"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Let me see"}}, parent_tool_use_id=None)
    else:
        done("I see.")
