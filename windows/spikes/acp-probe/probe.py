#!/usr/bin/env python3
"""ACP v1 capability probe (spike S1, #76).

Sends only `initialize` to each local agent over NDJSON stdio and records the
advertised capabilities. It never opens a session or sends a prompt, so it
spends no model quota and writes no agent session state.
"""
import json, os, select, subprocess, sys, tempfile, time

AGENTS = {
    "copilot": ["copilot", "--acp", "--stdio", "--no-auto-update", "--log-level", "none"],
    "gravity": ["agy", "acp"],
}

def probe(name, argv, timeout=20.0):
    cwd = tempfile.mkdtemp(prefix="acp-probe-")
    started = time.monotonic()
    try:
        child = subprocess.Popen(argv, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                 stderr=subprocess.DEVNULL, start_new_session=True)
    except FileNotFoundError:
        return {"agent": name, "available": False}
    request = {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": 1,
        "clientCapabilities": {"fs": {"readTextFile": False, "writeTextFile": False}, "terminal": False},
        "clientInfo": {"name": "coucou_acp_probe", "version": "0"}}}
    child.stdin.write((json.dumps(request) + "\n").encode()); child.stdin.flush()
    buffer, result, other = b"", None, []
    deadline = started + timeout
    while result is None and time.monotonic() < deadline:
        ready, _, _ = select.select([child.stdout], [], [], 0.2)
        if not ready:
            if child.poll() is not None: break
            continue
        chunk = os.read(child.stdout.fileno(), 65536)
        if not chunk: break
        buffer += chunk
        while b"\n" in buffer:
            line, buffer = buffer.split(b"\n", 1)
            try: message = json.loads(line)
            except ValueError: other.append("non-json line"); continue
            if message.get("id") == 1: result = message
            else: other.append(message.get("method", "response"))
    elapsed = round(time.monotonic() - started, 3)
    child.kill(); child.wait()
    os.rmdir(cwd) if not os.listdir(cwd) else None
    return {"agent": name, "argv": argv, "available": True, "initializeMs": int(elapsed * 1000),
            "response": result, "unsolicited": other}

if __name__ == "__main__":
    names = sys.argv[1:] or list(AGENTS)
    print(json.dumps([probe(n, AGENTS[n]) for n in names], indent=2))
