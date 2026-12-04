//! Python bindings for AgentIR.
//!
//! Phase 0 scaffold: proves the PyO3 build path. `compile()` and the mask
//! provider land in Phase 1; FFI error mapping (Rust taxonomy → Python
//! exceptions) is a Phase-1 spec item per eng review Q-2.

use pyo3::prelude::*;

#[pyfunction]
fn healthcheck() -> &'static str {
    agentir_core::healthcheck()
}

#[pymodule]
fn agentir_py(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(healthcheck, m)?)?;
    Ok(())
}
