"""AgentIR — grammar-constrained decoding for agent workloads.

Native core (`agentir.agentir`) plus Python-side integrations
(`agentir.logits`). See docs/architecture/PYTHON_API.md.
"""

import json as _json

from .agentir import *
from .agentir import __all__, __doc__  # noqa: F401
from .agentir import compile as _compile_native
from .logits import AgentIRLogitsProcessor
from .mlx_logits import AgentIRMlxProcessor
from .vllm_logits import AgentIRVllmProcessor


def compile(schema_json, tokenizer_json_path):
    """Compile a schema against a tokenizer.json → decode session.

    `schema_json` may be a JSON string or anything `json.dumps` accepts
    (dict, list, etc.).
    """
    if not isinstance(schema_json, str):
        schema_json = _json.dumps(schema_json)
    return _compile_native(schema_json, tokenizer_json_path)


__all__ = list(__all__) + [
    "AgentIRLogitsProcessor",
    "AgentIRMlxProcessor",
    "AgentIRVllmProcessor",
]
