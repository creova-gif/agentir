"""Local dev console backend — serves the ui/ console and a small JSON
API backed by real agentir functionality (compile, validate, decode).

Run: ``python -m agentir.console [--port 8080] [--artifacts DIR]``

Endpoints:
  GET  /api/artifacts                     list *.air in the artifacts dir
  POST /api/validate    {schema}          dialect validation
  POST /api/compile     {schema, name?}   compile -> .air artifact file
  POST /api/decode      {schema|air_path, tokenizer, policy?, max_steps?}
                                           real constrained decode loop
  GET  /api/export                        tar.gz of all artifacts, runs, audit
  GET  /api/changelog                     parsed CHANGELOG.md releases
  POST /api/check-endpoint {url}          real HTTP health probe (5s timeout)

Everything returned is computed live — no canned results. The decode
endpoint drives MaskSession with a deterministic policy ("greedy"
closer-biased or "walk" pseudo-random) and reports honest finish
status, including IncompleteOutput failures.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import tarfile
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse
from urllib.request import Request, urlopen

import agentir

try:
    import tokenizers as _hf_tokenizers  # display-only: id→token text
except ImportError:  # the wheel doesn't require it; decodes work without
    _hf_tokenizers = None

_PKG = Path(__file__).resolve().parent
_REPO = _PKG.parent.parent


def _res_dir(name: str) -> Path:
    """Resolve a static-resource dir.

    Dev checkout wins (repo copies are authoritative and always fresh);
    the packaged copies inside ``agentir/`` serve ``pip install``ed
    consoles. ``scripts/sync_console_assets.sh`` keeps the two in sync —
    ``tests/test_console_assets.py`` enforces it.
    """
    dev = _REPO / name
    return dev if dev.is_dir() else _PKG / name


UI_DIR = _res_dir("ui")
EXAMPLES_DIR = _res_dir("examples")
SITE_DIR = _res_dir("site")


def _changelog_path() -> Path:
    """Repo CHANGELOG first; packaged copy ships inside the wheel."""
    dev = _REPO / "CHANGELOG.md"
    return dev if dev.is_file() else _PKG / "CHANGELOG.md"


def _parse_changelog(path: Path) -> list[dict]:
    """Keep-a-Changelog structure → [{version, date, groups:[{name, items}]}]."""
    releases: list[dict] = []
    cur = group = None
    for line in path.read_text().splitlines():
        if line.startswith("## "):
            m = line[3:].strip()
            cur = {"version": m, "groups": []}
            releases.append(cur)
            group = None
        elif line.startswith("### ") and cur is not None:
            group = {"name": line[4:].strip(), "items": []}
            cur["groups"].append(group)
        elif line.startswith("- ") and group is not None:
            group["items"].append(line[2:].strip())
    return releases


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


def _load_tokenizer(req: dict):
    """HF tokenizer for display text only — optional; the Rust core loads
    tokenizer.json itself, so decodes work without the Python package."""
    if _hf_tokenizers is None:
        return None
    try:
        return _hf_tokenizers.Tokenizer.from_file(req["tokenizer"])
    except (OSError, ValueError, RuntimeError, KeyError):
        return None


def _rank_key(tok):
    def rank_key(tid: int):
        text = (tok.id_to_token(tid) if tok else "") or ""
        # byte-level BPE hides whitespace as glyphs (ĉ=tab, Ċ=\n); check the
        # decoded form so whitespace never wins over content tokens.
        decoded = (tok.decode([tid], skip_special_tokens=False)
                   if tok else text)
        text = text.replace("▁", " ")
        # '" ' first: inside a string value, '}' and ']' are legal CONTENT, so
        # preferring the quote closes the open lexeme instead of degenerating
        # into "} } } …" content forever.
        closers = {'"': 0, "}": 1, "]": 2}
        if not decoded.strip():
            r = 5  # whitespace last — legal forever, never advances the FSM
        elif text in closers:
            r = closers[text]
        elif text.startswith(("{", "[")):
            r = 4
        else:
            r = 3
        return (r, len(text), tid)
    return rank_key


def _air_meta(path: Path) -> dict:
    """Parse a .air file's JSON header into honest display metadata."""
    try:
        d = json.loads(path.read_text())
    except (OSError, ValueError) as e:
        return {"ok": False, "error": f"{type(e).__name__}: {e}"}
    ir = d.get("ir")
    if not isinstance(ir, dict):
        return {"ok": False,
                "error": f"malformed .air bundle: ir is {type(ir).__name__}"}
    fields = [f for f in (ir.get("fields") or []) if isinstance(f, dict)]
    enums = 0

    def _walk(ty, depth):
        nonlocal enums
        if not isinstance(ty, dict):
            return depth
        if ty.get("kind") == "enum":
            enums += 1
        best = depth
        for f in ty.get("fields") or []:
            best = max(best, _walk(f.get("ty"), depth + 1))
        return best

    depth = 0
    for f in fields:
        depth = max(depth, _walk(f.get("ty"), 1))
    mt = d.get("mask_table") or {}
    tok = d.get("tokenizer") or {}
    return {
        "ok": True,
        "air_version": d.get("air_version"),
        "dialect": d.get("dialect"),
        "tokenizer_bound": bool(d.get("tokenizer")),
        "vocab_size": tok.get("vocab_size"),
        "table_states": len(mt.get("entries") or []),
        "table_masks": mt.get("count"),
        "table_vocab": mt.get("vocab_size"),
        "explored": mt.get("explored"),
        "skipped_exact": mt.get("skipped_exact"),
        "budget_exceeded": mt.get("budget_exceeded"),
        "canon_key_version": mt.get("canon_key_version"),
        "fields": [{"name": f.get("name"),
                    "required": bool(f.get("required")),
                    "kind": (f.get("ty") or {}).get("kind")}
                   for f in fields],
        "required_fields": sum(1 for f in fields if f.get("required")),
        "enums": enums,
        "depth": depth,
        "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
    }


def _artifact_file(artifacts_dir: Path, name: str) -> Path:
    """Resolve an artifact name strictly inside the artifacts dir.

    Component-aware containment (a string prefix check lets
    ``../artifacts-private/x.air`` escape a dir named ``artifacts``);
    downloads/describes are restricted to ``.air`` bundles."""
    p = (artifacts_dir / name).resolve()
    root = artifacts_dir.resolve()
    if (not p.is_relative_to(root) or p == root
            or p.suffix != ".air" or not p.is_file()):
        raise FileNotFoundError(f"no artifact named {name!r}")
    return p


# Bound the artifacts dir itself — the ledgers are capped, but
# compile/import could otherwise fill the disk with .air bundles.
# 2 GiB is generous for a workspace (largest observed bundle ~37MB).
ARTIFACTS_MAX_BYTES = 2 * 1024 * 1024 * 1024


def _artifacts_dir_bytes(artifacts_dir: Path) -> int:
    if not artifacts_dir.is_dir():
        return 0
    return sum(f.stat().st_size for f in artifacts_dir.rglob("*")
               if f.is_file())


def _check_artifacts_quota(artifacts_dir: Path, incoming: int) -> None:
    used = _artifacts_dir_bytes(artifacts_dir)
    if used + incoming > ARTIFACTS_MAX_BYTES:
        mib = 1024 * 1024
        raise ValueError(
            f"artifacts dir quota exceeded — {used // mib} MiB used of "
            f"{ARTIFACTS_MAX_BYTES // mib} MiB cap; export or delete "
            "artifacts first")


# Serializes read-modify-write cycles on the ledgers (runs.jsonl,
# audit.jsonl) — ThreadingHTTPServer can interleave concurrent
# decode/trace/delete handlers. Writes publish via tmp+rename so a
# reader never observes a truncated file.
_LEDGER_LOCK = threading.Lock()


def _atomic_write(path: Path, text: str) -> None:
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text)
    os.replace(tmp, path)


_run_counter = 0


def step_id() -> int:
    global _run_counter
    _run_counter += 1
    return _run_counter


_RUN_ENV: dict | None = None


def _env_manifest() -> dict:
    """Environment manifest attached to every recorded run (T5 parity
    with benchmarks/env_manifest.py) — computed once per server start."""
    global _RUN_ENV
    if _RUN_ENV is None:
        import platform
        import subprocess
        import sys
        env = {
            "platform": platform.platform(),
            "machine": platform.machine(),
            "python": sys.version.split()[0],
            "agentir": getattr(agentir, "__version__", "in-place"),
        }
        try:
            out = subprocess.run(
                ["git", "rev-parse", "--short", "HEAD"],
                capture_output=True, text=True, timeout=10, check=False)
            env["git_sha"] = out.stdout.strip() if out.returncode == 0 else None
        except (OSError, subprocess.SubprocessError):
            env["git_sha"] = None
        _RUN_ENV = env
    return dict(_RUN_ENV)


def _record_run(artifacts_dir: Path, rec: dict) -> None:
    """Append a decode/trace run to runs.jsonl (bounded, newest kept).
    A ``detail`` key is split out into runs/<run_id>.json — it carries the
    full token stream / step trace that runs.jsonl is too small to hold."""
    artifacts_dir.mkdir(parents=True, exist_ok=True)
    rec.setdefault("env", _env_manifest())
    detail = rec.pop("detail", None)
    if detail is not None:
        try:
            runs_dir = artifacts_dir / "runs"
            runs_dir.mkdir(parents=True, exist_ok=True)
            rid = rec.get("run_id") or "run"
            (runs_dir / f"{rid}.json").write_text(json.dumps(detail))
            rec["has_detail"] = True
        except OSError:
            pass
    runs_file = artifacts_dir / "runs.jsonl"
    line = json.dumps(rec)
    try:
        with _LEDGER_LOCK:
            prior = (runs_file.read_text().splitlines()
                     if runs_file.exists() else [])
            prior = [l for l in prior if l.strip()]
            evicted = prior[:-199] if len(prior) > 199 else []
            prior = prior[-199:]
            prior.append(line)
            _atomic_write(runs_file, "\n".join(prior) + "\n")
            for line_ in evicted:  # drop detail payloads of evicted runs
                try:
                    rid = json.loads(line_).get("run_id")
                    if rid:
                        (artifacts_dir / "runs" / f"{rid}.json").unlink(
                            missing_ok=True)
                except (ValueError, OSError):
                    continue
    except OSError:
        pass  # run history is best-effort; never fail the request


def _read_runs(artifacts_dir: Path) -> list:
    runs_file = artifacts_dir / "runs.jsonl"
    if not runs_file.is_file():
        return []
    runs = []
    for line in runs_file.read_text().splitlines():
        if line.strip():
            try:
                runs.append(json.loads(line))
            except ValueError:
                continue
    return list(reversed(runs))


def _audit(artifacts_dir: Path, action: str, resource: str,
           client: str = "local") -> None:
    """Append a console action to audit.jsonl (bounded, newest kept).

    Local-mode events only — actor is `local`, source `console`.
    Workspace/auth/SSO events exist only in hosted mode."""
    try:
        artifacts_dir.mkdir(parents=True, exist_ok=True)
        rec = {"ts": time.time(), "actor": "local", "action": action,
               "resource": resource, "source": "console", "ip": client}
        audit_file = artifacts_dir / "audit.jsonl"
        with _LEDGER_LOCK:
            prior = (audit_file.read_text().splitlines()
                     if audit_file.exists() else [])
            prior = [l for l in prior if l.strip()][-999:]
            prior.append(json.dumps(rec))
            _atomic_write(audit_file, "\n".join(prior) + "\n")
    except OSError:
        pass  # audit is best-effort; never fail the request


def _read_audit(artifacts_dir: Path) -> list:
    audit_file = artifacts_dir / "audit.jsonl"
    if not audit_file.is_file():
        return []
    events = []
    for line in audit_file.read_text().splitlines():
        if line.strip():
            try:
                events.append(json.loads(line))
            except ValueError:
                continue
    return list(reversed(events))


def _pick(allowed: list, step: int, policy: str, rank_key) -> int:
    if policy == "walk":
        return allowed[(step * 37 + 11) % len(allowed)]
    return min(allowed, key=rank_key)


def _trace(req: dict, artifacts_dir: Path) -> dict:
    """Real per-step mask trace for the debugger — every cell measured live."""
    if req.get("air"):
        air = _artifact_file(artifacts_dir, req["air"])
        req = {**req, "air_path": str(air)}
    sess = _open_session(req)
    max_steps = int(req.get("max_steps") or 128)
    sample_k = int(req.get("sample_k") or 24)
    policy = req.get("policy") or "greedy"
    tok = _load_tokenizer(req)
    rank_key = _rank_key(tok)
    vocab = sess.vocab_size()

    steps: list[dict] = []
    err = None
    finished = False
    step = 0
    t_start = time.perf_counter()
    try:
        while not sess.is_complete() and step < max_steps:
            # hits captured BEFORE allowed_ids() — that call is what does
            # the mask-table lookup, so the delta isolates this step's src
            hits_before = (sess.table_hits()
                           if hasattr(sess, "table_hits") else None)
            allowed = sess.allowed_ids()
            if not allowed:
                break
            hits_after = (sess.table_hits()
                          if hits_before is not None else None)
            tid = _pick(allowed, step, policy, rank_key)
            sess.feed_ids([tid])
            src = None
            if hits_before is not None:
                src = "table" if hits_after > hits_before else "live"
            top = sorted(allowed, key=rank_key)[:sample_k]
            allowed_set = set(allowed)
            blocked_sample = []
            stride = max(1, vocab // 48)
            for i in range(0, vocab, stride):
                if i not in allowed_set:
                    blocked_sample.append(i)
                    if len(blocked_sample) >= 6:
                        break
            steps.append({
                "step": step,
                "chosen": {"id": tid,
                           "text": tok.id_to_token(tid) if tok else str(tid)},
                "allowed_count": len(allowed),
                "blocked_count": vocab - len(allowed),
                "allowed_top": [{"id": i,
                                 "text": tok.id_to_token(i) if tok else str(i)}
                                for i in top],
                "blocked_sample": [{"id": i,
                                    "text": tok.id_to_token(i) if tok else str(i)}
                                   for i in blocked_sample],
                "state_class": sess.state_class(),
                "source": src,
            })
            step += 1
        try:
            sess.finish()
            finished = True
        except agentir.IncompleteOutputError as e:
            err = str(e)
    except agentir.DeadEndError as e:
        err = f"DeadEnd: {e}"

    return {
        "policy": policy,
        "steps": steps,
        "finished": finished,
        "error": err,
        "elapsed_ms": round((time.perf_counter() - t_start) * 1000, 1),
        "vocab": vocab,
        "text": "".join(s["chosen"]["text"] for s in steps).replace("▁", " "),
    }


def _decode(req: dict) -> dict:
    sess = _open_session(req)
    max_steps = int(req.get("max_steps") or 512)
    policy = req.get("policy") or "greedy"
    vocab = sess.vocab_size()

    # Decode via allowed_ids() — exact token ids, no bitmask unpack.
    # allowed_ids is O(vocab) per call; fine for a dev tool.
    tok = _load_tokenizer(req)
    rank_key = _rank_key(tok)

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
            tid = _pick(allowed, step, policy, rank_key)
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
                    meta = _air_meta(p)
                    files.append({
                        "name": p.name,
                        "size_bytes": p.stat().st_size,
                        "modified": p.stat().st_mtime,
                        **{k: v for k, v in meta.items() if k != "fields"},
                    })
            _json(self, 200, {"artifacts": files})
            return
        if path == "/api/runs":
            _json(self, 200, {"runs": _read_runs(self.artifacts_dir)})
            return
        if path == "/api/run":
            from urllib.parse import parse_qs
            rid = (parse_qs(urlparse(self.path).query).get("id") or [""])[0]
            p = (self.artifacts_dir / "runs" / f"{rid}.json").resolve()
            root = (self.artifacts_dir / "runs").resolve()
            if not str(p).startswith(str(root)) or not p.is_file():
                _json(self, 404, {"error": "NotFound",
                                  "message": f"no detail for run {rid!r}"})
                return
            try:
                _json(self, 200, json.loads(p.read_text()))
            except ValueError as e:
                _json(self, 500, {"error": "CorruptDetail", "message": str(e)})
            return
        if path == "/api/config":
            d = self.artifacts_dir
            n_artifacts = len(list(d.glob("*.air"))) if d.is_dir() else 0
            _json(self, 200, {
                "artifacts_dir": str(d.resolve()),
                "artifacts": n_artifacts,
                "runs": len(_read_runs(d)),
                "env": _env_manifest(),
            })
            return
        if path == "/api/audit":
            events = _read_audit(self.artifacts_dir)[:500]
            _json(self, 200, {"events": events})
            return
        if path == "/api/download":
            from urllib.parse import parse_qs
            name = (parse_qs(urlparse(self.path).query).get("name") or [""])[0]
            try:
                p = _artifact_file(self.artifacts_dir, name)
            except FileNotFoundError as e:
                _json(self, 404, {"error": "NotFound", "message": str(e)})
                return
            data = p.read_bytes()
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition",
                             f'attachment; filename="{p.name}"')
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        if path == "/api/export":
            # Offboarding/portability bundle: everything the console
            # persists in the artifacts dir — *.air artifacts, the run
            # ledger, run details, and the audit trail.
            d = self.artifacts_dir
            members = sorted(d.glob("*.air")) if d.is_dir() else []
            for extra in ("runs.jsonl", "audit.jsonl"):
                p = d / extra
                if p.is_file():
                    members.append(p)
            runs_dir = d / "runs"
            if runs_dir.is_dir():
                members.extend(sorted(runs_dir.glob("*.json")))
            if not members:
                _json(self, 404, {"error": "NothingToExport",
                                  "message": "artifacts dir is empty"})
                return
            _audit(d, "workspace.export", f"{len(members)} files",
                   self.client_address[0])
            buf = io.BytesIO()
            with tarfile.open(fileobj=buf, mode="w:gz") as tar:
                for p in members:
                    tar.add(str(p), arcname=str(p.relative_to(d)))
            data = buf.getvalue()
            name = f"agentir-export-{time.strftime('%Y%m%d-%H%M%S')}.tar.gz"
            self.send_response(200)
            self.send_header("Content-Type", "application/gzip")
            self.send_header("Content-Disposition",
                             f'attachment; filename="{name}"')
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        if path == "/api/changelog":
            p = _changelog_path()
            if not p.is_file():
                _json(self, 404, {"error": "NoChangelog",
                                  "message": "no CHANGELOG.md in this install"})
                return
            _json(self, 200, {"releases": _parse_changelog(p)})
            return
        if path == "/api/describe":
            from urllib.parse import parse_qs
            name = (parse_qs(urlparse(self.path).query).get("name") or [""])[0]
            try:
                p = _artifact_file(self.artifacts_dir, name)
                meta = _air_meta(p)
                meta["name"] = p.name
                meta["size_bytes"] = p.stat().st_size
                meta["modified"] = p.stat().st_mtime
                meta["runs"] = [r for r in _read_runs(self.artifacts_dir)
                                if r.get("artifact") == p.name][:10]
                _json(self, 200, meta)
            except FileNotFoundError as e:
                _json(self, 404, {"error": "NotFound", "message": str(e)})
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
            if path == "/api/check-endpoint":
                url = (req.get("url") or "").strip()
                if not url:
                    raise ValueError("`url` is required")
                parsed = urlparse(url)
                if parsed.scheme not in ("http", "https") or not parsed.netloc:
                    raise ValueError("url must be http(s) with a host")
                t0 = time.perf_counter()
                try:
                    r = urlopen(Request(url, method="GET"), timeout=5)
                    status = r.status
                    r.close()
                    _json(self, 200, {"ok": 200 <= status < 400,
                                      "status": status,
                                      "latency_ms": round(
                                          (time.perf_counter() - t0) * 1000)})
                except Exception as e:  # noqa: BLE001 — report as result
                    _json(self, 200, {"ok": False,
                                      "latency_ms": round(
                                          (time.perf_counter() - t0) * 1000),
                                      "message": f"{type(e).__name__}: {e}"})
                return
            if path == "/api/check-tokenizer":
                tok_path = req.get("tokenizer") or ""
                if not tok_path:
                    raise ValueError("`tokenizer` is required")
                # Validate through the same loader decode uses — the
                # Rust core reads tokenizer.json natively. The Python
                # `tokenizers` package is display-only (id→text), never
                # a hard requirement.
                try:
                    sess = agentir.compile(
                        '{"type":"object","properties":{"ok":{"type":"boolean"}}}',
                        tok_path)
                    _json(self, 200, {"ok": True,
                                      "vocab_size": sess.vocab_size(),
                                      "token_text": _hf_tokenizers is not None})
                except (agentir.TokenizerError, agentir.SchemaError,
                        OSError, ValueError, RuntimeError) as e:
                    _json(self, 200, {"ok": False,
                                      "message": f"{type(e).__name__}: {e}"})
                return
            if path == "/api/validate":
                schema = _schema_str(req)
                # compile_artifact is the tokenizer-free validator
                # (same path the MCP validate tool uses).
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
                # Optional mask-table bake: tokenizer + budget binds the
                # artifact to that vocab (same contract as
                # `agentir compile --tokenizer T --mask-table-budget N`).
                budget = req.get("budget")
                tok = req.get("tokenizer") or None
                if budget is not None:
                    budget = int(budget)
                    if budget <= 0:
                        budget = None
                self.artifacts_dir.mkdir(parents=True, exist_ok=True)
                root = self.artifacts_dir.resolve()
                out = (self.artifacts_dir / name).resolve()
                if not out.is_relative_to(root):
                    raise ValueError("bad artifact name")
                # Compile beside the target, quota-check, then publish
                # by rename — a failed compile never leaves a partial
                # .air in the workspace.
                tmp = out.with_name(out.name + ".tmp")
                try:
                    agentir.compile_artifact(
                        schema, str(tmp),
                        mask_table_budget=budget,
                        tokenizer_json_path=tok)
                    # tmp already lives inside the dir — the size walk
                    # counts it, so the check needs no incoming delta.
                    _check_artifacts_quota(self.artifacts_dir, 0)
                    os.replace(tmp, out)
                finally:
                    tmp.unlink(missing_ok=True)
                _audit(self.artifacts_dir, "artifact.compile", name,
                       self.client_address[0])
                meta = _air_meta(out)
                _json(self, 200, {
                    "ok": True, "name": name,
                    "size_bytes": out.stat().st_size,
                    "path": str(out),
                    "tokenizer_bound": meta.get("tokenizer_bound"),
                    "table_states": meta.get("table_states"),
                    "table_masks": meta.get("table_masks"),
                    "budget_exceeded": meta.get("budget_exceeded"),
                })
            elif path == "/api/import":
                name = req.get("name") or ""
                content = req.get("content") or ""
                if not name.endswith(".air"):
                    name += ".air"
                # validate it actually parses as an .air bundle
                try:
                    d = json.loads(content)
                except ValueError as e:
                    raise ValueError(f"not valid .air JSON: {e}")
                # structural validation — a malformed `ir` (e.g. an int)
                # would save fine then poison _air_meta for every listing
                if not isinstance(d.get("air_version"), int) \
                        or not isinstance(d.get("ir"), dict):
                    raise ValueError(
                        "not an .air bundle (air_version:int + ir:object)")
                self.artifacts_dir.mkdir(parents=True, exist_ok=True)
                root = self.artifacts_dir.resolve()
                out = (self.artifacts_dir / name).resolve()
                if not out.is_relative_to(root):
                    raise ValueError("bad artifact name")
                if out.exists() and not req.get("force"):
                    _json(self, 409, {
                        "ok": False,
                        "error": f"{name} already exists "
                                 "(pass force:true to overwrite)"})
                    return
                _check_artifacts_quota(self.artifacts_dir,
                                       len(content.encode("utf-8")))
                # Native validation — parse the full bundle before it
                # lands in the workspace. ArtifactError = corrupt/staged
                # rejection; TokenizerError = bundle parsed (imports
                # don't carry a tokenizer path, so that error is the
                # success signal for structure).
                fd, tmp = tempfile.mkstemp(suffix=".air")
                try:
                    with os.fdopen(fd, "w") as f:
                        f.write(content)
                    try:
                        agentir.session_from_artifact(tmp, "/dev/null")
                    except agentir.ArtifactError as e:
                        raise ValueError(
                            f"bundle rejected by artifact parser: {e}")
                    except (agentir.TokenizerError, OSError):
                        pass  # structure valid; tokenizer intentionally absent
                finally:
                    Path(tmp).unlink(missing_ok=True)
                out.write_text(content)
                _audit(self.artifacts_dir, "artifact.import", name,
                       self.client_address[0])
                _json(self, 200, {"ok": True, "name": name,
                                  "size_bytes": out.stat().st_size})
            elif path == "/api/decode":
                if req.get("air"):
                    air = _artifact_file(self.artifacts_dir, req["air"])
                    req = {**req, "air_path": str(air)}
                r = _decode(req)
                _record_run(self.artifacts_dir, {
                    "run_id": f"run_{int(time.time())}_{step_id()}",
                    "ts": time.time(),
                    "kind": "decode",
                    "artifact": req.get("air") or req.get("air_path")
                                or "inline-schema",
                    "tokenizer": req.get("tokenizer"),
                    "policy": r["policy"],
                    "steps": r["steps"],
                    "finished": r["finished"],
                    "error": r.get("error"),
                    "elapsed_ms": r.get("elapsed_ms"),
                    "mean_us": r["mean_us_per_step"],
                    "p50_us": r["p50_us_per_step"],
                    "table_hits": r.get("table_hits"),
                    "live_computes": r.get("live_computes"),
                    "vocab": r["vocab"],
                    "text_head": r["text"][:80],
                    "detail": {"tokens": r["tokens"],
                               "text": r["text"],
                               "tokens_truncated": r["tokens_truncated"]},
                })
                _audit(self.artifacts_dir, "run.decode",
                       req.get("air") or "inline-schema",
                       self.client_address[0])
                _json(self, 200, r)
            elif path == "/api/trace":
                r = _trace(req, self.artifacts_dir)
                _record_run(self.artifacts_dir, {
                    "run_id": f"run_{int(time.time())}_{step_id()}",
                    "ts": time.time(),
                    "kind": "trace",
                    "artifact": req.get("air") or req.get("air_path")
                                or "inline-schema",
                    "tokenizer": req.get("tokenizer"),
                    "policy": r["policy"],
                    "steps": len(r["steps"]),
                    "finished": r["finished"],
                    "error": r.get("error"),
                    "elapsed_ms": r.get("elapsed_ms"),
                    "table_hits": None,
                    "vocab": r["vocab"],
                    "text_head": r["text"][:80],
                    "detail": {"steps": r["steps"][:200],
                               "steps_truncated": len(r["steps"]) > 200,
                               "text": r["text"]},
                })
                _audit(self.artifacts_dir, "run.trace",
                       req.get("air") or "inline-schema",
                       self.client_address[0])
                _json(self, 200, r)
            elif path == "/api/delete":
                name = req.get("name") or ""
                p = _artifact_file(self.artifacts_dir, name)
                p.unlink()
                _audit(self.artifacts_dir, "artifact.delete", p.name,
                       self.client_address[0])
                _json(self, 200, {"ok": True, "deleted": p.name})
            elif path == "/api/clear-runs":
                runs_file = self.artifacts_dir / "runs.jsonl"
                n = len(_read_runs(self.artifacts_dir))
                with _LEDGER_LOCK:
                    _atomic_write(runs_file, "")
                    for p in (self.artifacts_dir / "runs").glob("*.json"):
                        p.unlink(missing_ok=True)
                _audit(self.artifacts_dir, "runs.clear",
                       f"{n} recorded runs", self.client_address[0])
                _json(self, 200, {"ok": True, "cleared": n})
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
    try:
        server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    except OSError as e:
        raise SystemExit(
            f"agentir-console: cannot bind 127.0.0.1:{args.port} "
            f"({e.strerror or e}) — another process holds the port; "
            f"pass --port to pick another"
        ) from e
    print(f"agentir console → http://127.0.0.1:{args.port}/playground.html")
    print(f"artifacts dir: {Handler.artifacts_dir.resolve()}")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
