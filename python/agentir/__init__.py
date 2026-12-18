"""AgentIR — grammar-constrained decoding for agent workloads.

Native core (`agentir.agentir`) plus Python-side integrations
(`agentir.logits`). See docs/architecture/PYTHON_API.md.
"""

from .agentir import *  # noqa: F401,F403
from .agentir import __doc__, __all__  # noqa: F401
from .logits import AgentIRLogitsProcessor
from .mlx_logits import AgentIRMlxProcessor

__all__ = list(__all__) + ["AgentIRLogitsProcessor", "AgentIRMlxProcessor"]
