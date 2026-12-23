"""Negative-path tests for the MCP error-channel contract.

Operational failures (missing/corrupt artifacts, unwritable outputs)
must RAISE — FastMCP surfaces them as MCP `isError`. Domain rejections
(invalid schema, bad tokenizer) return {"ok": False} with stable
`code`/`path` fields instead. The two channels must not be conflated:
a missing file returning {"ok": false} hides an operational failure
from the agent.

Skips when the optional `mcp` package (or the `agentir` native module)
isn't installed.
"""

import os
import tempfile
import unittest

try:
    import agentir.mcp_server as srv
except ImportError:
    srv = None

_VALID_SCHEMA = (
    '{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]}'
)


@unittest.skipUnless(srv is not None, "mcp package or agentir native module not installed")
class TestMcpErrorChannels(unittest.TestCase):
    def test_missing_artifact_raises_for_iserror(self):
        with self.assertRaises(FileNotFoundError):
            srv.agentir_inspect_artifact("/nonexistent/x.air")

    def test_corrupt_artifact_raises_for_iserror(self):
        with tempfile.NamedTemporaryFile(
            suffix=".air", delete=False, mode="w"
        ) as f:
            f.write("{not json")
            path = f.name
        try:
            with self.assertRaises(ValueError):
                srv.agentir_inspect_artifact(path)
        finally:
            os.unlink(path)

    def test_compile_unwritable_output_raises_for_iserror(self):
        # OSError on write — operational, must propagate (the old
        # catch-all turned this into {"ok": false}, hiding the failure).
        with self.assertRaises(OSError):
            srv.agentir_compile_schema(
                _VALID_SCHEMA, output_path="/nonexistent-dir-xyz/x.air"
            )

    def test_domain_rejection_returns_ok_false_with_code_path(self):
        r = srv.agentir_validate_schema('{"type": "frobnicate"}')
        self.assertFalse(r["valid"])
        self.assertEqual(r["code"], "E_SCHEMA")
        self.assertIn("path", r)


@unittest.skipUnless(srv is not None, "mcp package or agentir native module not installed")
class TestMcpInstall(unittest.TestCase):
    def test_install_merges_preserving_other_servers(self):
        import json
        import pathlib

        with tempfile.TemporaryDirectory() as td:
            cfg_path = pathlib.Path(td) / "mcp.json"
            cfg_path.write_text(
                json.dumps({"mcpServers": {"other": {"command": "other-tool"}}})
            )
            out_path, cfg, changed = srv.install_client_config(
                "cursor", path=cfg_path
            )
            self.assertTrue(changed)
            self.assertEqual(out_path, cfg_path)
            self.assertEqual(
                cfg["mcpServers"]["other"], {"command": "other-tool"}
            )
            entry = cfg["mcpServers"]["agentir"]
            self.assertTrue(
                entry["command"].endswith("agentir-mcp")
                or entry["args"] == ["-m", "agentir.mcp_server"]
            )

    def test_install_is_idempotent(self):
        import json
        import pathlib

        with tempfile.TemporaryDirectory() as td:
            cfg_path = pathlib.Path(td) / "mcp.json"
            _, cfg1, changed1 = srv.install_client_config("cursor", path=cfg_path)
            cfg_path.write_text(json.dumps(cfg1))
            _, cfg2, changed2 = srv.install_client_config("cursor", path=cfg_path)
            self.assertTrue(changed1)
            self.assertFalse(changed2)
            self.assertIn("agentir", cfg2["mcpServers"])

    def test_install_creates_missing_config(self):
        import pathlib

        with tempfile.TemporaryDirectory() as td:
            cfg_path = pathlib.Path(td) / "sub" / "mcp.json"
            _, cfg, changed = srv.install_client_config("cursor", path=cfg_path)
            self.assertTrue(changed)
            self.assertEqual(list(cfg), ["mcpServers"])


if __name__ == "__main__":
    unittest.main()
