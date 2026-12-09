//! Safety policies and cycle guards preventing adversarial PDF `DoS` loops.

use std::collections::HashSet;
use std::hash::Hash;

use crate::error::{ZunError, ZunResult};

/// Resource caps protecting the viewer and CLI from malformed/adversarial PDFs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SafetyPolicy {
    pub max_recursion_depth: u16,
    pub max_xref_chain: u16,
    pub max_tile_bytes: usize,
    pub max_raster_pixels_before_limited_cache: u64,
    pub per_doc_timeout_ms: u64,
}

impl Default for SafetyPolicy {
    fn default() -> Self {
        Self {
            max_recursion_depth: 64,
            max_xref_chain: 32,
            max_tile_bytes: 32 * 1024 * 1024,
            max_raster_pixels_before_limited_cache: 16_000_000,
            per_doc_timeout_ms: 2_000,
        }
    }
}

/// Visited-node + recursion-depth guard for `/Outlines`, `/Pages`, `/XObject`, and `/Prev` trees.
#[derive(Debug, Clone)]
pub struct CycleGuard<T: Eq + Hash> {
    max_depth: u16,
    active: HashSet<T>,
    stack_depth: u16,
    context: &'static str,
}

impl<T: Eq + Hash + Clone> CycleGuard<T> {
    /// Create a new cycle guard for a named structural traversal.
    #[must_use]
    pub fn new(max_depth: u16, context: &'static str) -> Self {
        Self {
            max_depth,
            active: HashSet::new(),
            stack_depth: 0,
            context,
        }
    }

    /// Enter a node; errors immediately if already active on the current DFS path or too deep.
    pub fn enter(&mut self, node: T) -> ZunResult<()> {
        if self.stack_depth >= self.max_depth {
            return Err(ZunError::LimitExceeded(format!(
                "{} recursion depth exceeded {}",
                self.context, self.max_depth
            )));
        }
        if !self.active.insert(node) {
            return Err(ZunError::CycleDetected(self.context.to_string()));
        }
        self.stack_depth += 1;
        Ok(())
    }

    /// Leave a node when backtracking out of recursion.
    pub fn leave(&mut self, node: &T) {
        if self.active.remove(node) {
            self.stack_depth = self.stack_depth.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_guard_catches_cycles_and_allows_shared_dag_siblings() {
        let mut guard = CycleGuard::new(4, "outlines");
        guard.enter(10_u32).expect("root ok");
        guard.enter(20_u32).expect("child ok");
        assert!(matches!(
            guard.enter(10_u32),
            Err(ZunError::CycleDetected(_))
        ));
        guard.leave(&20_u32);
        // Sibling reuse after backtracking is valid DAG sharing, not a cycle.
        guard.enter(20_u32).expect("dag reuse ok");
    }

    #[test]
    fn cycle_guard_enforces_max_depth() {
        let mut guard = CycleGuard::new(2, "xobjects");
        guard.enter(1_u32).expect("depth 1");
        guard.enter(2_u32).expect("depth 2");
        assert!(matches!(
            guard.enter(3_u32),
            Err(ZunError::LimitExceeded(_))
        ));
    }
}
