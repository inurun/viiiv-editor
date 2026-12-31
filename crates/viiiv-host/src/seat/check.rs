use std::num::NonZeroUsize;

use tracing::info;
use viiiv_core::{Kind, RowId, Ver};
use viiiv_plugin_host::{Check, Error, Event, PluginId, Seen, Skipped};

use super::{
    CHECK, Cause, CheckState, CheckView, JobKey, MAX_ATTEMPTS, MAX_FAILURE_CHARS, Open, Seat,
    Target, wait,
};
use crate::desk::Reported;

/// What a server can check in time, and what a person can wait for.
const MAX_PART_ROWS: usize = 200;
const MAX_PART_BYTES: usize = 256 << 10;
/// Rows that are looked at while the script is locked.
const MAX_SCANNED_ROWS: usize = 5_000;

impl Open {
    /// From now on the person sees that the check has begun.
    pub(super) fn show_check(&mut self, number: u64, plugin: &PluginId, check: &Check) {
        let total = match check.rows.len() {
            0 => self.session.order().len(),
            count => count,
        };
        let view = CheckView {
            number,
            plugin: plugin.clone(),
            title: check.title.clone(),
            state: CheckState::Running,
            done: 0,
            total,
            skipped: Vec::new(),
            error: None,
        };
        self.session.notes.checks.insert(plugin.clone(), view);
    }

    /// The state stays if the check has ended already.
    pub(super) fn end_check(&mut self, number: u64, plugin: &PluginId, state: CheckState) {
        let view = self.session.notes.checks.get_mut(plugin);
        let view = view.filter(|it| it.number == number && it.state == CheckState::Running);
        if let Some(view) = view {
            view.state = state;
        }
    }
}

impl Seat {
    /// Goes through the lines part by part, so nobody waits for the script and nothing found is lost.
    pub(super) fn check(
        &self,
        target: &Target,
        ticket: u64,
        key: &JobKey,
        check: &Check,
        cause: &Cause,
    ) {
        let id = &key.plugin;
        let result = self.check_all(target, ticket, key, check, cause);
        let is_allowed = cause.permit.run(|| ()).is_ok();
        let state = match (&result, is_allowed) {
            (Ok(true), _) => CheckState::Done,
            (Err(_), true) => CheckState::Failed,
            _ => CheckState::Stopped,
        };
        info!(job = ticket, state = ?state, "check finished");
        // Fails only if the script was closed, and the check with it.
        let _ = self.0.script.with_opening(target.opening, |open| {
            open.running.retain(|running| running.ticket != ticket);
            open.end_check(ticket, id, state);
            let view = open.session.notes.checks.get_mut(id);
            let failed = view.filter(|it| it.number == ticket && it.state == CheckState::Failed);
            if let (Some(view), Err(error)) = (failed, result) {
                view.error = Some(error.shortened(MAX_FAILURE_CHARS));
            }
        });
        let _ = self.start_waiting(target);
        self.changed(None);
    }

    /// Ends the check of the plugin. What it has found stays.
    pub fn stop_check(&self, id: &PluginId) -> Reported<()> {
        self.with_open(|open| {
            let is_it = |key: &JobKey| key.plugin == *id && key.id == CHECK;
            open.running.retain(|running| !is_it(&running.key));
            let view = open.session.notes.checks.get_mut(id);
            if let Some(view) = view.filter(|view| view.state == CheckState::Running) {
                view.state = CheckState::Stopped;
            }
        })?;
        self.changed(None);
        Ok(())
    }

    /// Returns false if it was stopped.
    fn check_all(
        &self,
        target: &Target,
        ticket: u64,
        key: &JobKey,
        check: &Check,
        cause: &Cause,
    ) -> Reported<bool> {
        // Rows that come later are not checked, so it ends.
        let rows = self.with_target(target, |open| {
            if check.rows.is_empty() {
                open.session.order()
            } else {
                check.rows.clone().into()
            }
        })?;
        let wanted = check.max_rows.map_or(MAX_PART_ROWS, NonZeroUsize::get);
        let mut max_rows = wanted.min(MAX_PART_ROWS);
        let mut at = 0;
        while at < rows.len() {
            if !self.is_latest(target, ticket, key) {
                return Ok(false);
            }
            cause.permit.run(|| ())?;
            let (part, next) = self.next_part(target, &rows, at, max_rows)?;
            let count = part.len();
            if count > 0 {
                let event = Event::Check(check.step(part));
                let asked = self.with_target(target, |open| {
                    target.plugin.update(open.session.script(), event)
                })?;
                if matches!(asked, Err(Error::InputTooLarge)) && count > 1 {
                    max_rows = count / 2;
                    continue;
                }
                // One line that is too large by itself is passed over.
                if !matches!(asked, Err(Error::InputTooLarge)) {
                    let mut reply = wait(asked)?;
                    self.skip(target, ticket, reply.skipped)?;
                    if let Some(job) = reply.jobs.pop() {
                        let output = self.run(target, ticket, key, &job, cause);
                        if !self.is_latest(target, ticket, key) {
                            return Ok(false);
                        }
                        let skipped = self.keep(target, check, &reply.seen, &output, cause)?;
                        self.skip(target, ticket, skipped)?;
                    }
                }
            }
            at = next;
            self.with_check(target, ticket, |view| view.done = at)?;
            self.changed(None);
        }
        Ok(true)
    }

    fn skip(&self, target: &Target, ticket: u64, skipped: Vec<Skipped>) -> Reported<()> {
        self.with_check(target, ticket, |view| {
            skipped.into_iter().for_each(|skipped| view.skip(skipped));
        })
    }

    fn with_check(
        &self,
        target: &Target,
        ticket: u64,
        change: impl FnOnce(&mut CheckView),
    ) -> Reported<()> {
        self.with_target(target, |open| {
            let id = &target.plugin.manifest().id;
            let view = open.session.notes.checks.get_mut(id);
            view.filter(|view| view.number == ticket).map(change);
        })
    }

    /// The next lines that say something, and where to go on.
    fn next_part(
        &self,
        target: &Target,
        rows: &[RowId],
        start: usize,
        max_rows: usize,
    ) -> Reported<(Vec<RowId>, usize)> {
        self.with_target(target, |open| {
            let all = open.session.script().rows();
            let mut part = Vec::new();
            let mut bytes = 0;
            let mut at = start;
            for id in rows[start..].iter().take(MAX_SCANNED_ROWS) {
                let row = all.get(*id).filter(|row| row.kind == Kind::Line);
                if let Some(row) = row.filter(|row| !row.text.trim().is_empty()) {
                    bytes += row.text.len();
                    let is_full = part.len() == max_rows || bytes > MAX_PART_BYTES;
                    if is_full && !part.is_empty() {
                        break;
                    }
                    part.push(*id);
                }
                at += 1;
            }
            (part, at)
        })
    }

    /// Keeps what the plugin makes of the answer about the rows that are still the same.
    fn keep(
        &self,
        target: &Target,
        check: &Check,
        seen: &Seen,
        output: &Reported<String>,
        cause: &Cause,
    ) -> Reported<Vec<Skipped>> {
        let plugin = &target.plugin;
        for _ in 0..MAX_ATTEMPTS {
            let asked = self.with_target(target, |open| {
                let script = open.session.script();
                let step = check.step(plugin.unchanged(script, seen));
                let event = Event::Checked(step, output.clone());
                plugin.update(script, event)
            })?;
            let reply = wait(asked)?;
            let kept = self.with_target(target, |open| {
                if !plugin.is_current(open.session.script(), &reply.seen) {
                    return Ok(false);
                }
                let id = &plugin.manifest().id;
                let write = || {
                    if !reply.edits.is_empty() {
                        // The rows are as the plugin saw them.
                        let session = &mut open.session;
                        session.commit(&cause.author, reply.edits, Ver::MAX)?;
                    }
                    open.session.write_notes(id, reply.notes)
                };
                cause.permit.run(write)?.map(|()| true)
            })?;
            let kept: Reported<bool> = kept;
            if kept? {
                return Ok(reply.skipped);
            }
        }
        // Somebody works on these lines, so what was found would be out of date anyway.
        Ok(Vec::new())
    }
}
