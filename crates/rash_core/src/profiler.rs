use std::cell::RefCell;
use std::time::{Duration, Instant};

/// An active profiling scope returned by `Profiler::start`.
pub struct ProfileHandle {
    index: usize,
    start_time: Instant,
}

#[derive(Clone)]
struct ScopeRecord {
    name: String,
    depth: usize,
    duration: Option<Duration>,
}

#[derive(Clone)]
struct ProfilerState {
    records: Vec<ScopeRecord>,
    active_stack: Vec<usize>,
}

/// A simple single-threaded hierarchical profiler.
#[derive(Clone)]
pub struct Profiler {
    state: RefCell<ProfilerState>,
}

impl std::fmt::Debug for Profiler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.get_report())
    }
}

impl Profiler {
    /// Creates a new, empty `Profiler`.
    pub fn new() -> Self {
        Self {
            state: RefCell::new(ProfilerState {
                records: Vec::new(),
                active_stack: Vec::new(),
            }),
        }
    }

    /// Starts a new profiling scope and returns its handle.
    pub fn start(&self, name: &str) -> ProfileHandle {
        let mut state = self.state.borrow_mut();
        let depth = state.active_stack.len();
        let index = state.records.len();

        state.records.push(ScopeRecord {
            name: name.to_string(),
            depth,
            duration: None,
        });
        state.active_stack.push(index);

        ProfileHandle {
            index,
            start_time: Instant::now(),
        }
    }

    /// Stops and commits the scope associated with `handle`.
    pub fn stop(&self, handle: ProfileHandle) {
        let elapsed = handle.start_time.elapsed();
        let mut state = self.state.borrow_mut();

        // Pop until we reach this handle's index (handles out-of-order drops gracefully)
        while let Some(top_idx) = state.active_stack.pop() {
            if top_idx == handle.index {
                break;
            }
        }

        if let Some(record) = state.records.get_mut(handle.index) {
            record.duration = Some(elapsed);
        }
    }

    /// Prints a space-indented flamegraph-style tree of recorded scopes.
    pub fn get_report(&self) -> String {
        const LIMIT: usize = 10;

        let state = self.state.borrow();
        let records = &state.records;

        let mut report = String::new();
        report.push_str("=== Profile Report ===\n");
        let mut child_counts: Vec<usize> = vec![0];
        let mut skip_from_depth: Option<usize> = None;

        for (i, record) in records.iter().enumerate() {
            // If we exited a truncated subtree, resume normal printing
            if let Some(skip_depth) = skip_from_depth {
                if record.depth < skip_depth {
                    skip_from_depth = None;
                } else {
                    continue;
                }
            }

            // Resize tracking stack to match current depth and reset deeper levels
            child_counts.resize(record.depth + 1, 0);

            if child_counts[record.depth] >= LIMIT {
                // Count how many remaining sibling scopes exist under the same parent
                let mut remaining_siblings = 0;
                for future in &records[i..] {
                    if future.depth < record.depth {
                        break; // Exited the current parent scope
                    }
                    if future.depth == record.depth {
                        remaining_siblings += 1;
                    }
                }

                let indent = "  ".repeat(record.depth);
                report.push_str(&format!("{}... and {} more\n", indent, remaining_siblings));

                // Skip this sibling, its descendants, and all following siblings at this level
                skip_from_depth = Some(record.depth);
                continue;
            }

            child_counts[record.depth] += 1;

            let indent = "  ".repeat(record.depth);
            match record.duration {
                Some(dur) => report.push_str(&format!("{}{} ({:.3?})\n", indent, record.name, dur)),
                None => report.push_str(&format!("{}{} (unclosed)\n", indent, record.name)),
            }
        }
        report.push_str("======================");
        report
    }
}

impl Default for Profiler {
    fn default() -> Self {
        Self::new()
    }
}
