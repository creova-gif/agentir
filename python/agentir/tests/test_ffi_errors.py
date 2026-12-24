"""FFI error mapping pins — docs/architecture/PYTHON_API.md's
"Error mapping (Rust taxonomy → Python exceptions)" table is a spec;
these tests keep the PyO3 boundary honest against it.

Tokenizer-dependent rows (DeadEndError, IncompleteOutputError) need a
real tokenizer.json fixture the repo doesn't carry — those are covered
by the bench/integration paths; the first-stage failures here need none.
"""

import os
import tempfile
import unittest

try:
    import agentir
except ImportError:
    agentir = None

_VALID_SCHEMA = (
    '{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]}'
)


@unittest.skipUnless(agentir is not None, "agentir native module not installed")
class TestFfiErrorMapping(unittest.TestCase):
    def _tmp(self, suffix=""):
        fd, path = tempfile.mkstemp(suffix=suffix)
        os.close(fd)
        self.addCleanup(lambda: os.path.exists(path) and os.unlink(path))
        return path

    def test_corrupt_air_raises_artifact_error(self):
        path = self._tmp(".air")
        with open(path, "wb") as f:
            f.write(b"not an artifact")
        with self.assertRaises(agentir.ArtifactError):
            agentir.session_from_artifact(path, "/nonexistent/tok.json")

    def test_bad_schema_json_raises_schema_error(self):
        with self.assertRaises(agentir.SchemaError):
            agentir.compile("not json", "/nonexistent/tok.json")

    def test_domain_violation_raises_schema_error(self):
        with self.assertRaises(agentir.SchemaError):
            agentir.compile_artifact('{"type":"frobnicate"}', self._tmp(".air"))

    def test_missing_tokenizer_raises_tokenizer_error(self):
        air = self._tmp(".air")
        agentir.compile_artifact(_VALID_SCHEMA, air)
        with self.assertRaises(agentir.TokenizerError):
            agentir.session_from_artifact(air, "/nonexistent/tok.json")

    def test_hash_artifact_bad_json_raises_value_error(self):
        with self.assertRaises(ValueError):
            agentir.hash_artifact("not json")

    def test_table_budget_without_tokenizer_raises_value_error(self):
        with self.assertRaises(ValueError):
            agentir.compile_artifact(
                _VALID_SCHEMA, self._tmp(".air"), mask_table_budget=8
            )

    def test_compile_artifact_roundtrip_file_exists(self):
        air = self._tmp(".air")
        agentir.compile_artifact(_VALID_SCHEMA, air)
        self.assertGreater(os.path.getsize(air), 0)


if __name__ == "__main__":
    unittest.main()
