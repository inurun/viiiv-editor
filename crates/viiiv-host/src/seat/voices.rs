use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use viiiv_core::{ClientId, Kind, RowId, Time, Ver};
use viiiv_plugin_host::{Error, LineVoice, PluginId, Surface, Text, VoiceFile};

use super::{Cause, Events, MAX_ATTEMPTS, MAX_EVENTS, MAX_STEP_ROWS, Open, Seat, Target};
use crate::desk::Reported;
use crate::permit::Permit;
use crate::texts;

/// Before a line without a start, like an export with its first options.
const GAP_MS: u64 = 300;

/// What a plugin plays for a line. It is asked again only after something that it may depend on has changed.
pub(super) struct Voiced {
    plugin: PluginId,
    artifact: String,
    action: String,
    /// Nothing until it is made.
    sound: Option<Sound>,
}

#[derive(Clone, Copy)]
struct Sound {
    /// Nothing if the file does not tell.
    length_ms: Option<u64>,
}

impl Voiced {
    fn new(plugin: PluginId, voice: LineVoice) -> Self {
        let sound = |file: VoiceFile| Sound {
            length_ms: file.length_ms(),
        };
        Self {
            plugin,
            artifact: voice.artifact,
            action: voice.action,
            sound: voice.file.map(sound),
        }
    }
}

/// What the jobs that have not ended are about. It is made once for many lines, since there may be many jobs too.
struct Busy<'a>(HashSet<(&'a PluginId, Option<RowId>)>);

impl Busy<'_> {
    /// A job without a row is about every line.
    fn has(&self, plugin: &PluginId, row: RowId) -> bool {
        self.0.contains(&(plugin, Some(row))) || self.0.contains(&(plugin, None))
    }
}

/// Voices that a person asked for together, also while others of them were still made.
pub(super) struct Batch {
    pub(super) id: u64,
    total: usize,
    is_stopped: Arc<AtomicBool>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicesView {
    /// Those that could be made now.
    pub missing: usize,
    pub making: Option<Making>,
    pub failed: Option<FailedVoices>,
    /// Of the whole script when it is played.
    pub length_ms: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Making {
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct FailedVoices {
    pub count: usize,
    /// The first of them, with its place in the script and what went wrong.
    pub row: RowId,
    pub index: usize,
    pub reason: Text,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Heard {
    pub length_ms: u64,
    /// Nothing after the last one.
    pub line: Option<HeardLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeardLine {
    pub row: RowId,
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    /// Nothing is heard for its time without one.
    pub voice: Option<HeardVoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HeardVoice {
    pub plugin: PluginId,
    pub artifact: String,
}

/// When a line is heard.
struct Place<'a> {
    row: RowId,
    index: usize,
    start_ms: u64,
    end_ms: u64,
    voiced: Option<&'a Voiced>,
}

impl From<Place<'_>> for HeardLine {
    fn from(place: Place<'_>) -> Self {
        Self {
            row: place.row,
            index: place.index,
            start_ms: place.start_ms,
            end_ms: place.end_ms,
            voice: place.voiced.map(|voiced| HeardVoice {
                plugin: voiced.plugin.clone(),
                artifact: voiced.artifact.clone(),
            }),
        }
    }
}

/// One line after the other: none starts before the last one ends, or before its own start.
#[derive(Default)]
struct Schedule {
    end_ms: u64,
    is_begun: bool,
}

impl Schedule {
    /// Nothing for a line that has neither a sound nor a time.
    fn place(&mut self, time: Time, sound: Option<Sound>) -> Option<(u64, u64)> {
        let [start, end] = [time.start_ms(), time.end_ms()].map(|ms| ms.map(u64::from));
        let own = start.zip(end).map(|(start, end)| end.saturating_sub(start));
        let length = match sound {
            Some(sound) => sound.length_ms.or(own).unwrap_or(0).max(1),
            None => own?,
        };
        let gap = if self.is_begun { GAP_MS } else { 0 };
        let start = start.unwrap_or(self.end_ms + gap).max(self.end_ms);
        self.end_ms = start + length;
        self.is_begun = true;
        Some((start, self.end_ms))
    }
}

impl Seat {
    /// What there is to hear and to make.
    pub fn voices(&self) -> Reported<VoicesView> {
        self.ask_for_voices()?;
        self.with_open(|open| {
            let (mut missing, mut count, mut first) = (0, 0, None);
            let busy = open.busy();
            for (index, row, voiced) in open.voiced() {
                if voiced.sound.is_some() || busy.has(&voiced.plugin, row) {
                    continue;
                }
                missing += 1;
                let Some(reason) = open.failures.get(&(voiced.plugin.clone(), Some(row))) else {
                    continue;
                };
                count += 1;
                first.get_or_insert((row, index, reason));
            }
            VoicesView {
                missing,
                making: open.making(),
                failed: first.map(|(row, index, reason)| FailedVoices {
                    count,
                    row,
                    index,
                    reason: reason.clone(),
                }),
                length_ms: open.places().last().map_or(0, |line| line.end_ms),
            }
        })
    }

    /// What is heard at `ms` or next, or from `row` on if there is one.
    pub fn heard(&self, row: Option<RowId>, ms: u64) -> Reported<Heard> {
        self.ask_for_voices()?;
        self.with_open(|open| {
            let from = row.map(|row| open.session.index_of(row).ok_or_else(texts::no_line));
            let from = from.transpose()?;
            let (mut found, mut length_ms) = (None, 0);
            for line in open.places() {
                length_ms = line.end_ms;
                let is_next = from.map_or(line.end_ms > ms, |from| line.index >= from);
                if found.is_none() && is_next {
                    found = Some(line);
                }
            }
            Ok(Heard {
                length_ms,
                line: found.map(HeardLine::from),
            })
        })?
    }

    /// Makes the voices that are missing or out of date, as many as one action may start.
    pub fn update_voices(&self, author: &ClientId, permit: Permit) -> Reported<()> {
        self.ask_for_voices()?;
        let next = self.0.desk.next_number();
        let (id, permit, wanted) = self.with_open(|open| {
            let free = MAX_EVENTS.saturating_sub(open.running.len());
            let mut wanted: Vec<(PluginId, Vec<(RowId, String)>)> = Vec::new();
            let busy = open.busy();
            let is_wanted = |(_, row, voiced): &(usize, RowId, &Voiced)| {
                voiced.sound.is_none() && !busy.has(&voiced.plugin, *row)
            };
            for (_, row, voiced) in open.voiced().filter(is_wanted).take(free) {
                let line = (row, voiced.action.clone());
                match wanted.iter_mut().find(|(id, _)| *id == voiced.plugin) {
                    Some((_, lines)) => lines.push(line),
                    None => wanted.push((voiced.plugin.clone(), vec![line])),
                }
            }
            let count: usize = wanted.iter().map(|(_, lines)| lines.len()).sum();
            let last = open.making().and(open.batch.take());
            let mut batch = last.unwrap_or_else(|| Batch {
                id: next,
                total: 0,
                is_stopped: Arc::default(),
            });
            batch.total += count;
            let (id, is_stopped) = (batch.id, batch.is_stopped.clone());
            open.batch = Some(batch);
            let permit = Permit::new(move |run| {
                if !is_stopped.load(Ordering::Acquire) {
                    // Refused is as good as not run.
                    let _ = permit.run(run);
                }
            });
            (id, permit, wanted)
        })?;
        for (plugin, lines) in wanted {
            let subjects: Vec<_> = lines.iter().map(|(row, _)| Some(*row)).collect();
            let events = Events::Actions(lines);
            let cause = Cause {
                batch: Some(id),
                ..Cause::of(author, Ver::MAX, permit.clone())
            };
            self.send_events(&plugin, &subjects, &events, &cause)?;
        }
        Ok(())
    }

    /// Those that are made already stay. What is on its way is thrown away.
    pub fn stop_voices(&self) -> Reported<()> {
        self.with_open(|open| {
            if let Some(batch) = open.batch.take() {
                batch.is_stopped.store(true, Ordering::Release);
                let is_left = |batched| batched == Some(batch.id);
                let running = &mut open.running;
                running.retain(|it| it.waiting.is_none() || !is_left(it.batch));
            }
        })?;
        self.changed(None);
        Ok(())
    }

    /// Asks the plugins about the lines that changed since the last time.
    fn ask_for_voices(&self) -> Reported<()> {
        // Somebody else may be asking for the same.
        let turn = &self.0.script.voices_turn;
        let _turn = turn.lock().unwrap_or_else(|poisoned| {
            turn.clear_poison();
            poisoned.into_inner()
        });
        let voicers = self.voicers()?;
        let mut left = self.with_open(|open| open.session.lines().count() / MAX_STEP_ROWS)?;
        left += MAX_ATTEMPTS;
        while left > 0 {
            left -= 1;
            let (opening, rows) = self.with_open(|open| {
                open.forget_changed();
                let known = &open.voices;
                let lines = open.session.lines().map(|(_, row)| row.id);
                let unknown = lines.filter(|row| !known.contains_key(row));
                (open.number, unknown.take(MAX_STEP_ROWS).collect::<Vec<_>>())
            })?;
            if rows.is_empty() {
                break;
            }
            let mut found: HashMap<_, _> = rows.into_iter().map(|row| (row, None)).collect();
            for voicer in &voicers {
                self.ask_about(voicer, &mut found)?;
            }
            self.0.script.with_opening(opening, |open| {
                // What changed while the plugins were asked is asked again.
                let changed = open.forget_changed();
                if !changed.contains(&RowId::SCRIPT) {
                    found.retain(|row, _| !changed.contains(row));
                    open.learn(found);
                }
            })?;
        }
        Ok(())
    }

    fn ask_about(
        &self,
        voicer: &Target,
        found: &mut HashMap<RowId, Option<Voiced>>,
    ) -> Reported<()> {
        let id = &voicer.plugin.manifest().id;
        let unvoiced = found.iter().filter(|(_, voiced)| voiced.is_none());
        let rows: Vec<_> = unvoiced.map(|(row, _)| *row).collect();
        let (lines, answer) = self.with_target(voicer, |open| {
            let script = open.session.script();
            let lines = voicer.lines(script, rows)?;
            let answer = voicer.plugin.voices(script, &lines);
            Reported::Ok((lines, answer))
        })??;
        let voices = match answer.and_then(|answer| answer.recv().unwrap_or(Err(Error::Busy))) {
            Ok(voices) => voices,
            Err(Error::Busy) => return Err(Error::Busy.into()),
            // A plugin that fails must not keep the lines of the others silent.
            Err(_) => return Ok(()),
        };
        for (row, voice) in lines.into_iter().zip(voices) {
            found.insert(row, voice.map(|voice| Voiced::new(id.clone(), voice)));
        }
        Ok(())
    }

    /// The plugins that may have given a voice to a line of this script.
    pub(super) fn voicers(&self) -> Reported<Vec<Target>> {
        let used = self.with_open(|open| {
            let used = open.session.script().namespaces();
            used.cloned().collect::<HashSet<_>>()
        })?;
        let mut voicers = Vec::new();
        for (id, ns) in self.0.desk.shelf()?.enabled(Surface::LineRow) {
            match self.target(&id) {
                Ok(target) if target.reads().any(|ns| used.contains(ns)) => voicers.push(target),
                Err(error) if used.contains(&ns) => return Err(error),
                _ => {}
            }
        }
        Ok(voicers)
    }
}

impl Open {
    fn voiced(&self) -> impl Iterator<Item = (usize, RowId, &Voiced)> {
        let lines = self.session.lines();
        lines.filter_map(|(index, row)| Some((index, row.id, self.voices.get(&row.id)?.as_ref()?)))
    }

    fn busy(&self) -> Busy<'_> {
        let keys = self.running.iter().map(|running| &running.key);
        Busy(keys.map(|key| (&key.plugin, key.row)).collect())
    }

    /// Those that are heard, in order.
    fn places(&self) -> impl Iterator<Item = Place<'_>> {
        let mut schedule = Schedule::default();
        self.session.lines().filter_map(move |(index, row)| {
            let voiced = self.voices.get(&row.id).and_then(Option::as_ref);
            let voiced = voiced.filter(|voiced| voiced.sound.is_some());
            let sound = voiced.and_then(|voiced| voiced.sound);
            let (start_ms, end_ms) = schedule.place(row.time, sound)?;
            Some(Place {
                row: row.id,
                index,
                start_ms,
                end_ms,
                voiced,
            })
        })
    }

    /// Nothing once all of them are done.
    fn making(&self) -> Option<Making> {
        let batch = self.batch.as_ref()?;
        let running = self.running.iter().filter(|it| it.batch == Some(batch.id));
        let rows: HashSet<_> = running.map(|it| it.key.row).collect();
        (!rows.is_empty()).then(|| Making {
            done: batch.total.saturating_sub(rows.len()),
            total: batch.total,
        })
    }

    fn forget_changed(&mut self) -> HashSet<RowId> {
        let changed = self.session.take_changed();
        if changed.contains(&RowId::SCRIPT) {
            self.voices.clear();
        }
        for row in &changed {
            self.voices.remove(row);
        }
        changed
    }

    fn learn(&mut self, found: HashMap<RowId, Option<Voiced>>) {
        // Lines with the same text and the same speaker share one artifact.
        let sounds: HashMap<_, _> = found
            .values()
            .flatten()
            .filter_map(|voiced| Some((voiced.artifact.clone(), voiced.sound?)))
            .collect();
        self.voices.extend(found);
        if sounds.is_empty() {
            return;
        }
        for voiced in self.voices.values_mut().flatten() {
            if voiced.sound.is_none() {
                voiced.sound = sounds.get(&voiced.artifact).copied();
            }
        }
    }
}

impl Target {
    /// Everything that the plugin knows about a line except its text.
    fn reads(&self) -> impl Iterator<Item = &viiiv_core::Namespace> {
        let approved = self.plugin.approved().iter();
        let read = approved.filter_map(|capability| match capability {
            viiiv_plugin_host::Capability::ReadExt(ns) => Some(ns),
            _ => None,
        });
        std::iter::once(&self.plugin.manifest().namespace).chain(read)
    }

    /// Those of `rows` that are lines and that the plugin knows something about.
    pub(super) fn lines(
        &self,
        script: &viiiv_core::Script,
        rows: impl IntoIterator<Item = RowId>,
    ) -> Reported<Vec<RowId>> {
        let mut lines = Vec::new();
        for id in rows {
            if script.rows().get(id).map(|row| row.kind) != Some(Kind::Line) {
                continue;
            }
            for ns in self.reads() {
                let ext = script.ext(id, ns);
                if ext.map_err(|error| super::describe(&error))?.is_some() {
                    lines.push(id);
                    break;
                }
            }
        }
        Ok(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_follow_each_other_and_wait_for_their_times() {
        let mut schedule = Schedule::default();
        let sound = |ms| Some(Sound { length_ms: ms });
        let time = |start, end| Time::new(start, end).unwrap();
        let none = Time::default();
        for (time, sound, expected) in [
            (none, None, None),
            (none, sound(Some(1_000)), Some((0, 1_000))),
            (none, sound(Some(500)), Some((1_300, 1_800))),
            (time(Some(5_000), None), None, None),
            (time(Some(5_000), Some(6_000)), None, Some((5_000, 6_000))),
            // The one before is still heard.
            (
                time(Some(5_500), Some(9_000)),
                sound(Some(700)),
                Some((6_000, 6_700)),
            ),
            (
                time(Some(7_000), Some(7_400)),
                sound(None),
                Some((7_000, 7_400)),
            ),
            (none, sound(None), Some((7_700, 7_701))),
        ] {
            assert_eq!(schedule.place(time, sound), expected);
        }
    }

    #[test]
    fn a_job_is_about_its_line_or_about_all_lines_of_its_plugin() {
        let [own, other, wide] = ["test.own", "test.other", "test.wide"]
            .map(|id| PluginId::try_from(id.to_owned()).unwrap());
        let jobs = (1..=1_000).map(|row| (&own, Some(RowId(row))));
        let busy = Busy(jobs.chain([(&wide, None)]).collect());
        let count = |plugin| {
            (1..=50_000)
                .filter(|row| busy.has(plugin, RowId(*row)))
                .count()
        };
        assert_eq!([&own, &other, &wide].map(count), [1_000, 0, 50_000]);
    }
}
