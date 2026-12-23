//! What is known of one subsystem, and what comes of what it says. Nothing here reads the store or the clock.

use kelva_base::clock::{Moment, MonotonicTime};
use tracing::{info, warn};

use super::{Applied, Gap, LONGEST_SILENCE, NotTaken};

pub(super) struct Part {
    pub(super) applied: Applied,
    /// What it ran before the start, while it runs nothing. Nothing for one that may not go back.
    pub(super) goes_back_to: Option<u64>,
    /// Whether it is given that when it cannot take the head.
    can_go_back: bool,
    /// What it was given and has not answered.
    pub(super) has: Option<u64>,
    /// What it is given as soon as it can be.
    next: Option<u64>,
    /// Since when it owes an answer, to what it has or else to what is next.
    owes_since: Option<MonotonicTime>,
    /// Since when it owes the next one, while it has another.
    owes_next_since: Option<MonotonicTime>,
    /// Nobody tries before that to give it what is next: the store or the system has refused it.
    pub(super) paused_until: Option<MonotonicTime>,
    /// Whether the store has it as it is here.
    pub(super) is_stored: bool,
}

impl Part {
    /// One that runs nothing yet, and ran this before the start.
    pub(super) const fn new(
        subsystem: &'static str,
        ran: Option<u64>,
        can_go_back: bool,
        now: Moment,
    ) -> Self {
        Self {
            applied: Applied {
                subsystem,
                runs: None,
                since: now.civil(),
                gap: None,
            },
            goes_back_to: ran,
            can_go_back,
            has: None,
            next: None,
            owes_since: None,
            owes_next_since: None,
            paused_until: None,
            is_stored: true,
        }
    }

    /// The number of the revision that it is given as soon as it can be. Nothing while it has one.
    pub(super) const fn next(&self) -> Option<u64> {
        if self.has.is_some() { None } else { self.next }
    }

    /// That it is to take the head with this number, and owes an answer since then. One that runs it or has it already is
    /// given nothing.
    ///
    /// The time counts from the first one that it has not answered, or many publishes would hide that it hangs. Once there
    /// is a gap for that, the time begins anew.
    pub(super) fn is_to_take(&mut self, head: u64, since: MonotonicTime) {
        self.paused_until = None;
        if [self.applied.runs, self.has, self.next].contains(&Some(head)) {
            return;
        }
        let owes_one = self.next.is_some_and(|next| !self.is_known(next));
        self.next = Some(head);
        let owes = if self.has.is_some() {
            &mut self.owes_next_since
        } else {
            &mut self.owes_since
        };
        *owes = owes.filter(|_| owes_one).or(Some(since));
    }

    /// That it has what was next.
    pub(super) fn is_given(&mut self, now: MonotonicTime) {
        self.has = self.next.take();
        self.paused_until = None;
        // When it could not have it before, it has all of its time from now on.
        if self.applied.gap.as_ref().map(|gap| gap.revision) == self.has {
            self.owes_since = Some(now);
        }
    }

    /// That nobody can give it what was next.
    pub(super) fn cannot_be_given(&mut self) {
        if let Some(revision) = self.next.take() {
            self.owes_since = None;
            self.did_not_take(revision, NotTaken::NotOffered);
        }
    }

    /// What it says of a revision that it was given, however late that is.
    pub(super) fn has_answered(
        &mut self,
        revision: u64,
        answer: Result<(), NotTaken>,
        now: Moment,
    ) {
        // Somebody else's: of an applier that is gone, or of a revision from before the start.
        if self.has != Some(revision) {
            return;
        }
        self.has = None;
        match answer {
            Ok(()) => self.runs(revision, now),
            Err(why) => {
                self.did_not_take(revision, why);
                // It is without one since the start, and there is none newer to try first.
                let is_without = self.applied.runs.is_none() && self.can_go_back;
                if is_without && self.next.is_none() {
                    self.next = self.goes_back_to.filter(|before| *before < revision);
                }
            }
        }
        let since = self.owes_next_since.take();
        self.owes_since = self.next.map(|_| since.unwrap_or(now.monotonic()));
    }

    fn runs(&mut self, revision: u64, now: Moment) {
        let subsystem = self.applied.subsystem;
        info!(subsystem, revision, "a subsystem runs a site revision");
        self.applied.runs = Some(revision);
        self.applied.since = now.civil();
        self.applied.gap.take_if(|gap| gap.revision <= revision);
        self.goes_back_to = None;
        self.is_stored = false;
    }

    /// Notes a gap. It is told once at WARN for each revision, and that it cannot go back each time that it has tried.
    fn did_not_take(&mut self, revision: u64, why: NotTaken) {
        let (subsystem, runs, cause) = (self.applied.subsystem, self.applied.runs, why.code());
        let known = self.applied.gap.as_ref().map(|gap| gap.revision);
        match known {
            Some(newer) if newer > revision && self.goes_back_to == Some(revision) => {
                warn!(
                    subsystem,
                    revision, cause, "a subsystem cannot go back to a site revision"
                );
            }
            Some(same_or_newer) if same_or_newer >= revision => {
                info!(
                    subsystem,
                    revision, runs, cause, "a subsystem still does not take a site revision"
                );
            }
            _ => warn!(
                subsystem,
                revision, runs, cause, "a subsystem does not take a site revision"
            ),
        }
        if known <= Some(revision) {
            self.applied.gap = Some(Gap { revision, why });
            self.is_stored = false;
        }
    }

    /// Whether there is a gap that says all that is known of this revision. For one that it has, that is only its silence:
    /// it could not have it before, or has it once more.
    fn is_known(&self, revision: u64) -> bool {
        self.applied.gap.as_ref().is_some_and(|gap| {
            let is_all = self.has != Some(revision) || gap.why == NotTaken::NoAnswer;
            gap.revision > revision || gap.revision == revision && is_all
        })
    }

    /// The revisions of which it is to have a gap when it goes on saying nothing, each with the time for that. The newest
    /// is the last one.
    fn silences(&self) -> impl Iterator<Item = (u64, MonotonicTime)> {
        let first = self.has.or(self.next).zip(self.owes_since);
        let second = self.has.and(self.next).zip(self.owes_next_since);
        let both = first.into_iter().chain(second);
        let open = both.filter(|(revision, _)| !self.is_known(*revision));
        open.map(|(revision, since)| (revision, since.saturating_add(LONGEST_SILENCE)))
    }

    /// When it has the next gap for its silence. Nothing when it owes no answer.
    pub(super) fn has_a_gap_at(&self) -> Option<MonotonicTime> {
        self.silences().map(|(_, at)| at).min()
    }

    /// Notes a gap when its time is over. `is_at_work` is whether it still thinks about something.
    pub(super) fn is_due(&mut self, now: MonotonicTime, is_at_work: bool) {
        let over = self.silences().filter(|(_, at)| *at <= now).last();
        if let Some((revision, _)) = over {
            let is_silent = self.has.is_some() || is_at_work;
            let why = if is_silent {
                NotTaken::NoAnswer
            } else {
                NotTaken::NotOffered
            };
            self.did_not_take(revision, why);
        }
    }

    /// Whether it has said everything that it owes, or had its time for it.
    pub(super) fn has_settled(&self, now: MonotonicTime) -> bool {
        let ends = self.owes_since.map(|it| it.saturating_add(LONGEST_SILENCE));
        self.has.or(self.next).is_none() || ends.is_some_and(|ends| ends <= now)
    }
}
