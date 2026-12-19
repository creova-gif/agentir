"""Local dev console backend — serves the ui/ console and a small JSON
API backed by real agentir functionality (compile, validate, decode).

Run: ``python -m agentir.console [--port 8080] [--artifacts DIR]``

Endpoints:
  GET  /api/artifacts                     list *.air in the artifacts dir
  POST /api/validate    {schema}          dialect validation
  POST /api/compile     {schema, name?}   compile -> .air artifact file
  POST /api/decode      {schema|air_path, tokenizer, policy?, max_steps?}
                                           real constrained decode loop

Everything returned is computed live — no canned results. The decode
endpoint drives MaskSession with a deterministic policy ("greedy"
closer-biased or "walk" pseudo-random) and reports honest finish
status, including IncompleteOutput failures.
"""

from __future__ import annotations

import argparse
import json
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse

import agentir

UI_DIR = Path(__file__).resolve().parent.parent.parent / "ui"
EXAMPLES_DIR = Path(__file__).resolve().parent.parent.parent / "examples"
SITE_DIR = Path(__file__).resolve().parent.parent.parent / "site"


def _json(handler: BaseHTTPRequestHandler, code: int, obj) -> None:
    body = json.dumps(obj).encode()
    handler.send_response(code)
    handler.send_header("Content-Type", "application/json")
    handler.send_header("Content-Length", str(len(body)))
    handler.end_headers()
    handler.wfile.write(body)


def _read_json(handler: BaseHTTPRequestHandler) -> dict:
    n = int(handler.headers.get("Content-Length") or 0)
    if n <= 0 or n > 8 * 1024 * 1024:
        raise ValueError("missing or oversized JSON body")
    return json.loads(handler.rfile.read(n))


def _err(handler: BaseHTTPRequestHandler, exc: Exception) -> None:
    name = type(exc).__name__
    code = 400 if name in {
        "SchemaError", "TokenizerError", "ArtifactError",
        "DeadEndError", "IncompleteOutputError", "ValueError",
    } else 500
    _json(handler, code, {"error": name, "message": str(exc)})


def _schema_str(req: dict, key: str = "schema") -> str:
    v = req.get(key)
    if v is None:
        raise ValueError(f"`{key}` is required")
    return v if isinstance(v, str) else json.dumps(v)


def _open_session(req: dict):
    """MaskSession from either inline schema or a .air artifact path."""
    tokenizer = req.get("tokenizer")
    if not tokenizer:
        raise ValueError("`tokenizer` (path to tokenizer.json) is required")
    if req.get("air_path"):
        return agentir.session_from_artifact(req["air_path"], tokenizer)
    return agentir.compile(_schema_str(req), tokenizer)


def _decode(req: dict) -> dict:
    sess = _open_session(req)
    max_steps = int(req.get("max_steps") or 512)
    policy = req.get("policy") or "greedy"
    vocab = sess.vocab_size()

    # Decode via allowed_ids() — exact token ids, no bitmask unpack.
    # allowed_ids is O(vocab) per call; fine for a dev tool.
    tok = None
    try:
        from tokenizers import Tokenizer
        tok = Tokenizer.from_file(req["tokenizer"])
    except (ImportError, OSError, ValueError, RuntimeError):
        pass

    def rank_key(tid: int):
        text = (tok.id_to_token(tid) if tok else "") or ""
        # byte-level BPE hides whitespace as glyphs (ĉ=tab, Ċ=\n); check the
        # decoded form so whitespace never wins over content tokens.
        decoded = (tok.decode([tid], skip_special_tokens=False)
                   if tok else text)
        text = text.replace("▁", " ")
        closers = {"}": 0, "]": 1, '"': 2}
        if not decoded.strip():
            r = 5  # whitespace last — legal forever, never advances the FSM
        elif text in closers:
            r = closers[text]
        elif text.startswith(("{", "[")):
            r = 4
        else:
            r = 3
        return (r, len(text), tid)

    tokens: list[dict] = []
    t_start = time.perf_counter()
    step_times: list[float] = []
    err = None
    finished = False
    step = 0
    try:
        while not sess.is_complete() and step < max_steps:
            t = time.perf_counter_ns()
            allowed = sess.allowed_ids()
            if not allowed:
                break
            if policy == "walk":
                tid = allowed[(step * 37 + 11) % len(allowed)]
            else:
                tid = min(allowed, key=rank_key)
            sess.feed_ids([tid])
            step_times.append((time.perf_counter_ns() - t) / 1e9)
            if tok is not None:
                tokens.append({
                    "id": tid,
                    "text": tok.id_to_token(tid) or "",
                })
            step += 1
        try:
            sess.finish()
            finished = True
        except agentir.IncompleteOutputError as e:
            err = str(e)
    except agentir.DeadEndError as e:
        err = f"DeadEnd: {e}"

    mean_us = (sum(step_times) / len(step_times) * 1e6) if step_times else 0
    p50 = sorted(step_times)[len(step_times) // 2] * 1e6 if step_times else 0
    text = "".join(t["text"] for t in tokens).replace("▁", " ")
    stats = {}
    if hasattr(sess, "table_hits"):
        stats = {
            "table_hits": sess.table_hits(),
            "live_computes": sess.live_computes(),
        }
    return {
        "policy": policy,
        "steps": step,
        "max_steps": max_steps,
        "finished": finished,
        "error": err,
        "elapsed_ms": round((time.perf_counter() - t_start) * 1000, 1),
        "mean_us_per_step": round(mean_us, 1),
        "p50_us_per_step": round(p50, 1),
        "vocab": vocab,
        **stats,
        "text": text,
        "tokens": tokens[:2000],
        "tokens_truncated": len(tokens) > 2000,
    }


class Handler(BaseHTTPRequestHandler):
    artifacts_dir = Path("artifacts")

    def log_message(self, fmt, *args):  # quieter logs
        pass

    def _file(self, path: Path, ctype: str) -> None:
        try:
            data = path.read_bytes()
        except OSError:
            _json(self, 404, {"error": "NotFound", "message": str(path)})
            return
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        path = urlparse(self.path).path
        if path == "/api/artifacts":
            d = self.artifacts_dir
            files = []
            if d.is_dir():
                for p in sorted(d.glob("*.air")):
                    files.append({
                        "name": p.name,
                        "size_bytes": p.stat().st_size,
                        "modified": p.stat().st_mtime,
                    })
            _json(self, 200, {"artifacts": files})
            return
        if path.startswith("/api/"):
            _json(self, 404, {"error": "NotFound", "message": path})
            return
        # static: / -> ui/index.html, /playground.html etc.;
        # /examples/* serves the repo's example schemas read-only;
        # /site/* serves shared design tokens/logo the ui pages link to.
        rel = "index.html" if path in ("/", "") else path.lstrip("/")
        if rel.startswith("examples/"):
            base, sub = EXAMPLES_DIR, rel.removeprefix("examples/")
        elif rel.startswith("site/"):
            base, sub = SITE_DIR, rel.removeprefix("site/")
        else:
            base, sub = UI_DIR, rel
        target = (base / sub).resolve()
        root = base.resolve()
        if not str(target).startswith(str(root)) or not target.is_file():
            _json(self, 404, {"error": "NotFound", "message": path})
            return
        ctype = "text/html" if target.suffix == ".html" else \
            "text/css" if target.suffix == ".css" else \
            "image/svg+xml" if target.suffix == ".svg" else \
            "application/javascript" if target.suffix == ".js" else \
            "application/octet-stream"
        self._file(target, ctype)

    def do_POST(self):
        path = urlparse(self.path).path
        try:
            req = _read_json(self)
            if path == "/api/validate":
                schema = _schema_str(req)
                # compile_artifact is the tokenizer-free validator
                # (same path the MCP validate tool uses).
                import tempfile
                with tempfile.NamedTemporaryFile(
                        suffix=".air", delete=False) as tmp:
                    tmp_path = tmp.name
                try:
                    agentir.compile_artifact(schema, tmp_path)
                finally:
                    Path(tmp_path).unlink(missing_ok=True)
                _json(self, 200, {"valid": True, "dialect": "agentir-schema/0.1"})
            elif path == "/api/compile":
                schema = _schema_str(req)
                name = req.get("name") or "artifact.air"
                if not name.endswith(".air"):
                    name += ".air"
                self.artifacts_dir.mkdir(parents=True, exist_ok=True)
                out = self.artifacts_dir / name
                agentir.compile_artifact(schema, str(out))
                _json(self, 200, {
                    "ok": True, "name": name,
                    "size_bytes": out.stat().st_size,
                    "path": str(out),
                })
            elif path == "/api/decode":
                _json(self, 200, _decode(req))
            else:
                _json(self, 404, {"error": "NotFound", "message": path})
        except Exception as e:  # noqa: BLE001 — mapped to HTTP errors
            _err(self, e)


def main() -> None:
    ap = argparse.ArgumentParser(description="AgentIR local dev console")
    ap.add_argument("--port", type=int, default=8080)
    ap.add_argument("--artifacts", default="artifacts",
                    help="directory for compiled .air artifacts")
    args = ap.parse_args()
    Handler.artifacts_dir = Path(args.artifacts)
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    print(f"agentir console → http://127.0.0.1:{args.port}/playground.html")
    print(f"artifacts dir: {Handler.artifacts_dir.resolve()}")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
