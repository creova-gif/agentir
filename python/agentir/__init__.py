"""AgentIR — grammar-constrained decoding for agent workloads.

Native core (`agentir.agentir`) plus Python-side integrations
(`agentir.logits`). See docs/architecture/PYTHON_API.md.
"""

from .agentir import *
from .agentir import __all__, __doc__  # noqa: F401
from .logits import AgentIRLogitsProcessor
from .mlx_logits import AgentIRMlxProcessor
from .vllm_logits import AgentIRVllmProcessor

__all__ = list(__all__) + [
    "AgentIRLogitsProcessor",
    "AgentIRMlxProcessor",
    "AgentIRVllmProcessor",
]
