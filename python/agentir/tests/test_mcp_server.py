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


if __name__ == "__main__":
    unittest.main()
