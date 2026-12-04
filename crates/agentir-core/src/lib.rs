//! AgentIR compiler core.
//!
//! Phase 0 scaffold: crate boundary exists so the artifact/compiler/runtime
//! contract is enforced by crate visibility, not convention (eng review D13).
//! Real modules (schema IR, FSM compiler, artifact, mask provider) land in
//! Phase 1 per docs/product/MASTER_PLAN.md.

/// Placeholder healthcheck retained from the original stub.
pub fn healthcheck() -> &'static str {
    "ok"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_test() {
        assert_eq!(healthcheck(), "ok");
    }
}
