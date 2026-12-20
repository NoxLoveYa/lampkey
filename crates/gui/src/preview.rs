//! Keeping the daemon's preview in step with the draft: edits coalesce into one `PreviewProfile` per tick, and a
//! preview frame that was rendered before the daemon saw the latest edit is not drawn.

/// Pending edits. The controller arms a one-shot timer when [`Outbox::edit`] returns true and calls
/// [`Outbox::take`] when it fires, so a slider drag sends at most one `PreviewProfile` per tick.
#[derive(Debug, Default)]
pub struct Outbox {
    pending: bool,
}

impl Outbox {
    /// Notes an edit. True when this is the first since the last [`take`](Self::take): schedule the flush.
    pub fn edit(&mut self) -> bool {
        !std::mem::replace(&mut self.pending, true)
    }

    /// True when an edit is waiting to be sent.
    pub fn take(&mut self) -> bool {
        std::mem::take(&mut self.pending)
    }

    pub fn is_pending(&self) -> bool {
        self.pending
    }

    pub fn drop_pending(&mut self) {
        self.pending = false;
    }
}

/// Counts the previews the daemon has not answered yet. The pipe keeps order, so every `Preview` event read
/// before the reply of the latest `PreviewProfile` was rendered from an older draft.
#[derive(Debug, Default)]
pub struct FrameGate {
    unanswered: u32,
}

impl FrameGate {
    pub fn sent(&mut self) {
        self.unanswered += 1;
    }

    pub fn answered(&mut self) {
        self.unanswered = self.unanswered.saturating_sub(1);
    }

    /// Whether a frame from the daemon may replace what the canvas shows.
    ///
    /// With Apply live off the daemon is not shown the edits, so its frames would undo what the user painted:
    /// the canvas keeps its own state until the edits are applied, saved or reverted.
    pub fn accepts(&self, apply_live: bool, dirty: bool) -> bool {
        self.unanswered == 0 && (apply_live || !dirty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_edit_asks_for_a_flush() {
        let mut o = Outbox::default();
        assert!(o.edit());
        assert!(!o.edit());
        assert!(!o.edit());
        assert!(o.take(), "one request for the burst");
        assert!(!o.take(), "nothing left");
        assert!(o.edit(), "armed again after a take");
        assert!(o.is_pending());
        o.drop_pending();
        assert!(!o.take());
    }

    #[test]
    fn frames_wait_for_the_daemon_to_answer_the_edit() {
        let mut g = FrameGate::default();
        assert!(g.accepts(true, true));
        g.sent();
        g.sent();
        assert!(!g.accepts(true, true));
        g.answered();
        assert!(!g.accepts(true, true), "one preview is still unanswered");
        g.answered();
        assert!(g.accepts(true, true));
        g.answered();
        assert!(g.accepts(true, true), "an extra answer never goes negative");
        g.sent();
        assert!(!g.accepts(true, false));
    }

    #[test]
    fn with_apply_live_off_edits_are_not_overwritten() {
        let g = FrameGate::default();
        assert!(!g.accepts(false, true));
        assert!(g.accepts(false, false), "nothing to protect when saved");
        assert!(g.accepts(true, true));
    }
}
