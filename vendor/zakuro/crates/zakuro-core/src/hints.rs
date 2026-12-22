//! where a title ran in the interpreter while it had a recompiled lib, code 3dsrecomp missed
//! the addrs go in a file next to the lib and the next build takes them as funcs

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// how often addrs go to the file, in frames, so a minute
pub const SAVE_EVERY: u64 = 3600;

pub struct Hints {
    path: PathBuf,
    /// the exe's code, the only place addrs are the same every run
    text: Range<u32>,
    /// odd for Thumb
    seen: BTreeSet<u32>,
    saved: usize,
    /// thread ids whose previous executed instruction ran in the interpreter
    interpreting: BTreeSet<u32>,
}

impl Hints {
    /// hints for a lib, plus what an earlier run wrote down
    pub fn new(library: &Path, text: Range<u32>) -> Hints {
        let path = library.with_extension("hints");
        let seen: BTreeSet<u32> = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with('='))
            .filter_map(|line| u32::from_str_radix(line.trim_start_matches("0x"), 16).ok())
            .collect();
        let saved = seen.len();
        Hints { path, text, seen, saved, interpreting: BTreeSet::new() }
    }

    /// the lib ran some code on thread 0
    pub fn library_ran(&mut self) {
        self.library_ran_on(0);
    }

    /// the lib ran some code on the given thread
    pub fn library_ran_on(&mut self, thread: u32) {
        self.interpreting.remove(&thread);
    }

    /// the lib had code on thread 0 but not enough budget for the whole block
    pub fn library_declined(&mut self) {
        self.library_declined_on(0);
    }

    /// the lib had code on the given thread but not enough budget for the whole block, so the interpreter finishes it
    /// what it runs till the lib takes over again is known code, not missing code
    pub fn library_declined_on(&mut self, thread: u32) {
        self.interpreting.insert(thread);
    }

    /// the interpreter ran an instr at pc on thread 0 the lib has no code for
    pub fn interpreted(&mut self, pc: u32, thumb: bool) {
        self.interpreted_on(0, pc, thumb);
    }

    /// the interpreter ran an instr at pc on the given thread the lib has no code for
    /// right after lib code on that thread, that's where missing code starts
    pub fn interpreted_on(&mut self, thread: u32, pc: u32, thumb: bool) {
        let at = pc & !1;
        if self.interpreting.insert(thread) && self.text.contains(&at) {
            self.seen.insert(at | thumb as u32);
        }
    }

    /// writes the file when there's anything new
    pub fn save(&mut self) {
        if self.seen.len() == self.saved {
            return;
        }
        let mut text = String::from("# runtime indirect-branch entry hints (odd address indicates Thumb mode)\n");
        for address in &self.seen {
            text.push_str(&format!("{address:08X}\n"));
        }
        let partial = self.path.with_extension("hints.new");
        match std::fs::write(&partial, text).and_then(|()| std::fs::rename(&partial, &self.path)) {
            Ok(()) => self.saved = self.seen.len(),
            Err(error) => log::warn!("could not write {}, {error}", self.path.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_runs_after_the_library_declines_is_no_hint() {
        let library = std::env::temp_dir().join(format!("zakuro-hints-{}", std::process::id())).join("lib.so");
        let mut hints = Hints::new(&library, 0x0010_0000..0x0020_0000);
        // rest of a block the budget didn't cover
        hints.library_declined();
        hints.interpreted(0x0010_0004, false);
        hints.interpreted(0x0010_0008, false);
        assert!(hints.seen.is_empty());
        // code the lib doesn't have, right after it ran
        hints.library_ran();
        hints.interpreted(0x0010_0100, true);
        assert_eq!(hints.seen.iter().copied().collect::<Vec<_>>(), vec![0x0010_0101]);
    }

    #[test]
    fn thread_preemption_does_not_emit_mid_function_hints() {
        let library = std::env::temp_dir().join(format!("zakuro-hints-preempt-{}", std::process::id())).join("lib.so");
        let mut hints = Hints::new(&library, 0x0010_0000..0x0020_0000);
        // Thread 1 enters an uncompiled function at 0x0012_29EC
        hints.library_ran_on(1);
        hints.interpreted_on(1, 0x0012_29EC, false);
        // Thread 2 preempts and runs recompiled code
        hints.library_ran_on(2);
        // Thread 1 resumes mid-function at 0x0012_29FC: must NOT emit a second hint
        hints.interpreted_on(1, 0x0012_29FC, false);
        assert_eq!(hints.seen.iter().copied().collect::<Vec<_>>(), vec![0x0012_29EC]);
    }
}
