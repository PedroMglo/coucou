#!/usr/bin/env python3
"""Bounded native-provider probes for #76/#81; not Coucou integration acceptance."""
import argparse
from collections import deque
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[3]
PROMPT = "Reply with exactly COUCOU_PROBE_OK. Do not use tools or read any files."
COMMANDS = {
    "copilot": ["copilot", "--acp", "--stdio", "--no-auto-update", "--log-level", "none"],
    "agy": ["agy", "acp", "--disable-telemetry"],
    "codex": ["codex", "app-server", "--listen", "stdio://"],
}


class Wire:
    def __init__(self, child):
        self.child = child
        self.buffer = b""
        self.frames = deque()
        self.serial = 0
        self.total = 0

    def send(self, method, params, request=True):
        message = {"jsonrpc": "2.0", "method": method, "params": params}
        if request:
            self.serial += 1
            message["id"] = self.serial
        self.write(message)
        return message.get("id")

    def write(self, message):
        self.child.stdin.write((json.dumps(message) + "\n").encode())
        self.child.stdin.flush()

    def read(self, deadline):
        while not self.frames:
            if time.monotonic() >= deadline:
                raise TimeoutError("provider deadline")
            ready, _, _ = select.select([self.child.stdout], [], [], 0.1)
            if not ready:
                continue
            chunk = os.read(self.child.stdout.fileno(), 65536)
            if not chunk:
                raise EOFError("provider disconnected")
            self.total += len(chunk)
            if self.total > 8 * 1024 * 1024:
                raise ValueError("provider byte budget")
            self.buffer += chunk
            while b"\n" in self.buffer:
                line, self.buffer = self.buffer.split(b"\n", 1)
                self.frames.append(json.loads(line))
        return self.frames.popleft()

    def reject(self, message):
        if "id" not in message or "method" not in message:
            return
        if message["method"] == "session/request_permission":
            reply = {"result": {"outcome": {"outcome": "cancelled"}}}
        else:
            reply = {"error": {"code": -32601, "message": "Probe grants no client tools."}}
        self.write({"jsonrpc": "2.0", "id": message["id"], **reply})

    def rpc(self, method, params):
        request = self.send(method, params)
        deadline = time.monotonic() + 30
        deferred = []
        try:
            while True:
                message = self.read(deadline)
                if message.get("id") == request and "method" not in message:
                    if "error" in message:
                        raise ValueError(f"RPC error {message['error'].get('code')}")
                    return message["result"]
                if "method" in message and "id" not in message:
                    deferred.append(message)
                else:
                    self.reject(message)
        finally:
            self.frames.extendleft(reversed(deferred))


@contextmanager
def agent(name, model):
    with tempfile.TemporaryDirectory(prefix="coucou-ai-probe-") as cwd:
        command = list(COMMANDS[name])
        if name == "copilot" and model:
            command += ["--model", model]
        child = subprocess.Popen(command, cwd=cwd, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                 start_new_session=True)
        try:
            yield Wire(child), cwd
        finally:
            # Only the process group created for this probe, including workers.
            try:
                os.killpg(child.pid, signal.SIGTERM)
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait()
            except ProcessLookupError:
                child.wait()
            child.stdin.close()
            child.stdout.close()


def prompt_result(message):
    if "error" in message:
        return "rpc_error"
    return message.get("result", {}).get("stopReason", "missing_stop_reason")


def acp_turn(wire, session, cancel=False):
    text = ("Use the shell tool to run exactly `pwd` in this session directory. "
            "Do not read other files or change anything.") if cancel else PROMPT
    request = wire.send("session/prompt", {
        "sessionId": session, "prompt": [{"type": "text", "text": text}]})
    deadline = time.monotonic() + 45
    chunks = []
    kinds = []
    cancel_sent = False
    while True:
        message = wire.read(deadline)
        if message.get("method") == "session/request_permission":
            if message.get("params", {}).get("sessionId") != session:
                raise ValueError("permission session mismatch")
            kinds.extend(o.get("kind") for o in message["params"].get("options", []))
            wire.reject(message)
            if cancel:
                wire.send("session/cancel", {"sessionId": session}, request=False)
                cancel_sent = True
        elif message.get("method") == "session/update":
            params = message.get("params", {})
            if params.get("sessionId") != session:
                raise ValueError("update session mismatch")
            update = params.get("update", {})
            if update.get("sessionUpdate") == "agent_message_chunk":
                chunks.append(update.get("content", {}).get("text", ""))
        elif message.get("id") == request and "method" not in message:
            reason = prompt_result(message)
            return {"terminalReason": reason, "textChunks": len(chunks),
                    "markerObserved": "COUCOU_PROBE_OK" in "".join(chunks),
                    "permissionOptionKinds": kinds, "cancelSent": cancel_sent,
                    "cancelConfirmed": cancel_sent and reason == "cancelled"}
        else:
            wire.reject(message)


def probe_acp(name, model, live):
    with agent(name, model) as (wire, cwd):
        init = wire.rpc("initialize", {
            "protocolVersion": 1,
            "clientCapabilities": {"fs": {"readTextFile": False, "writeTextFile": False},
                                   "terminal": False},
            "clientInfo": {"name": "coucou_native_probe", "version": "1"}})
        created = wire.rpc("session/new", {"cwd": cwd, "mcpServers": []})
        session = created["sessionId"]
        models = created.get("models", {})
        catalog = models.get("availableModels", [])
        row = {"agent": name, "protocol": "ACP", "protocolVersion": init.get("protocolVersion"),
               "sessionCreated": bool(session), "selectedModel": models.get("currentModelId"),
               "models": [{"id": m.get("modelId"), "name": m.get("name")} for m in catalog]}
        if live:
            if model not in {m.get("modelId") for m in catalog}:
                raise ValueError("requested model absent from advertised catalog")
            if models.get("currentModelId") != model:
                wire.rpc("session/set_model", {"sessionId": session, "modelId": model})
                row["selectedModel"] = model
            row["completion"] = acp_turn(wire, session)
            # A denied tool can alter subsequent agent behaviour. Use a fresh
            # native session instead of relying on the completion's history.
            cancellation = wire.rpc("session/new", {"cwd": cwd, "mcpServers": []})
            cancellation_models = cancellation.get("models", {})
            if model not in {m.get("modelId") for m in cancellation_models.get("availableModels", [])}:
                raise ValueError("requested cancellation model absent from catalog")
            cancel_session = cancellation["sessionId"]
            if cancellation_models.get("currentModelId") != model:
                wire.rpc("session/set_model", {"sessionId": cancel_session, "modelId": model})
            row["cancellation"] = acp_turn(wire, cancel_session, cancel=True)
        # Close only when the agent advertises this extension.
        if "close" in init.get("agentCapabilities", {}).get("sessionCapabilities", {}):
            wire.rpc("session/close", {"sessionId": session})
            if live:
                wire.rpc("session/close", {"sessionId": cancel_session})
        return row


def probe_codex(model, live):
    with agent("codex", model) as (wire, cwd):
        wire.rpc("initialize", {"clientInfo": {"name": "coucou_native_probe", "version": "1"}})
        wire.send("initialized", {}, request=False)
        catalog = wire.rpc("model/list", {"limit": 100}).get("data", [])
        row = {"agent": "codex", "protocol": "app-server",
               "models": [{"id": m.get("model"), "name": m.get("displayName")} for m in catalog]}
        if not live:
            return row
        if model not in {m.get("model") for m in catalog}:
            raise ValueError("requested model absent from advertised catalog")
        created = wire.rpc("thread/start", {
            "cwd": cwd, "model": model, "modelProvider": "openai",
            "sandbox": "read-only", "approvalPolicy": "untrusted", "ephemeral": True})
        session = created["thread"]["id"]
        row.update(sessionCreated=bool(session), selectedModel=created.get("model"))
        if created.get("model") != model:
            raise ValueError("selected model mismatch")
        for cancel in (False, True):
            turn = wire.rpc("turn/start", {"threadId": session, "input": [
                {"type": "text", "text": PROMPT if not cancel else
                 "Count from 1 to 10000, one number per line. Do not use tools or files."}]})
            turn_id = turn["turn"]["id"]
            interrupted = False
            if cancel:
                interrupt_id = wire.send("turn/interrupt", {"threadId": session, "turnId": turn_id})
            chunks = []
            deadline = time.monotonic() + 45
            while True:
                message = wire.read(deadline)
                params = message.get("params", {})
                if cancel and message.get("id") == interrupt_id and "method" not in message:
                    interrupted = "error" not in message
                if message.get("method") == "item/agentMessage/delta":
                    if params.get("threadId") == session and params.get("turnId") == turn_id:
                        chunks.append(params.get("delta", ""))
                if (message.get("method") == "turn/completed"
                        and params.get("threadId") == session
                        and params.get("turn", {}).get("id") == turn_id):
                    status = params["turn"].get("status")
                    row["cancellation" if cancel else "completion"] = {
                        "terminalReason": status, "textChunks": len(chunks),
                        "markerObserved": "COUCOU_PROBE_OK" in "".join(chunks),
                        "cancelSent": cancel, "interruptAcknowledged": interrupted,
                        "cancelConfirmed": cancel and status == "interrupted"}
                    break
                wire.reject(message)
        return row


def probe_ollama(model, live, port=11434):
    def http(path, data=None):
        request = urllib.request.Request(f"http://127.0.0.1:{port}" + path,
                                         data=json.dumps(data).encode() if data else None,
                                         headers={"Content-Type": "application/json"})
        return urllib.request.urlopen(request, timeout=30)
    with http("/api/tags") as response:
        models = json.load(response)["models"]
    row = {"agent": "ollama", "protocol": "HTTP", "loopbackPort": port, "models": [
        {"id": m["name"], "digest": m.get("digest")} for m in models]}
    if not models:
        row["blocked"] = "empty_server_catalog"
    elif live:
        if model not in {m["name"] for m in models}:
            raise ValueError("requested model absent from local catalog")
        chunks = []
        done = False
        with http("/api/chat", {"model": model, "stream": True, "keep_alive": 0, "think": False,
                                "messages": [{"role": "user", "content": PROMPT}],
                                "options": {"num_predict": 64, "num_ctx": 2048}}) as response:
            deadline = time.monotonic() + 45
            for _ in range(512):
                if time.monotonic() >= deadline:
                    raise TimeoutError("Ollama deadline")
                line = response.readline(65537)
                if not line:
                    break
                if len(line) > 65536:
                    raise ValueError("Ollama frame budget")
                frame = json.loads(line)
                if "error" in frame:
                    raise ValueError("Ollama provider error")
                chunks.append(frame.get("message", {}).get("content", ""))
                if frame.get("done"):
                    done = True
                    break
        row["selectedModel"] = model
        row["completion"] = {"done": done, "textChunks": len(chunks),
                             "markerObserved": "COUCOU_PROBE_OK" in "".join(chunks)}
    return row


def successful(row, live):
    if row.get("failed") or row.get("blocked"):
        return False
    if not live:
        return True
    completion = row.get("completion", {})
    if not completion.get("markerObserved"):
        return False
    if row["agent"] == "ollama":
        return completion.get("done") is True
    return (completion.get("terminalReason") in ("end_turn", "completed")
            and row.get("cancellation", {}).get("cancelConfirmed") is True)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("agent", choices=[*COMMANDS, "ollama"])
    parser.add_argument("--model")
    parser.add_argument("--ollama-port", type=int, default=11434)
    parser.add_argument("--live", action="store_true", help="spends provider quota; owner approval required")
    args = parser.parse_args(argv)
    if args.live and not args.model:
        parser.error("--live requires an explicit --model; no automatic fallback")
    if args.live and args.model == "auto":
        parser.error("--live cannot use automatic model selection")
    if not 1 <= args.ollama_port <= 65535:
        parser.error("--ollama-port must be between 1 and 65535")
    started = time.monotonic()
    try:
        if args.agent == "ollama":
            row = probe_ollama(args.model, args.live, args.ollama_port)
        elif args.agent == "codex":
            row = probe_codex(args.model, args.live)
        else:
            row = probe_acp(args.agent, args.model, args.live)
    except (OSError, EOFError, TimeoutError, ValueError, KeyError) as error:
        row = {"agent": args.agent, "failed": type(error).__name__}
    row.update(schema=1, liveRequested=args.live, ok=successful(row, args.live),
               requestedModel=args.model, observedAt=datetime.now(timezone.utc).isoformat(),
               elapsedMs=round((time.monotonic() - started) * 1000),
               sourceRevision=subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
               probeSha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
               scope="native provider only; not Coucou adapter, UI or installed acceptance",
               installedAcceptance=False, issuesClosed=False)
    print(json.dumps(row, indent=2))
    return 0 if row["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
