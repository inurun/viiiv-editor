mod texts;
mod wav;

use serde::{Deserialize, Serialize};
use viiiv_plugin::{
    Action, Capability, Choice, Context, Direction, Event, ExportCall, ExportPart, ExportRow,
    ExportRows, ExtWrite, Guest, Job, JobResult, Manifest, Piece, Request, RowKind, Script, Select,
    Shortcut, Slider, SlotChange, SlotValue, Subject, Surface, Switch, Task, Text, Tier, UiKind,
    UiNode, View, Voice, VoiceSlice, When, button, ext_of, node, unknown_action, unknown_input,
    unreadable,
};

use wav::{Format, header};

const NAMESPACE: &str = "audio-export";
const EXPORT: &str = "export";
const GAP: &str = "gap";
const SKIP: &str = "skip";
const RATE: &str = "rate";
/// Of the first voice.
const SAME_RATE: &str = "same";
const RATES: [u32; 3] = [24_000, 44_100, 48_000];
const DEFAULT_GAP_SECONDS: f64 = 0.3;
const MAX_GAP_SECONDS: f64 = 5.0;
const MAX_SHOWN_CHARS: usize = 20;

/// How this script is exported.
#[derive(Clone, Serialize, Deserialize)]
struct Options {
    /// Between two lines if the second has no start.
    gap_ms: u32,
    /// Leaves out lines whose voice is not made instead of refusing the export.
    skip: bool,
    /// Samples per second, or as in the first voice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rate: Option<u32>,
}

impl Options {
    fn of(context: &Context) -> Self {
        let ext = ext_of(&context.settings, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or(Self {
                gap_ms: to_ms(DEFAULT_GAP_SECONDS),
                skip: false,
                rate: None,
            })
    }
}

fn to_ms(seconds: f64) -> u32 {
    (seconds.clamp(0.0, MAX_GAP_SECONDS) * 1_000.0).round() as u32
}

#[derive(Serialize, Deserialize)]
struct ExportOptions {
    script: String,
    options: Options,
}

/// What the earlier parts of an export have come to.
#[derive(Default, Serialize, Deserialize)]
struct Progress {
    script: String,
    format: Option<Format>,
    /// Bytes of samples so far.
    length: u64,
    written: u64,
    /// Lines that no plugin gives a voice.
    voiceless: u64,
    /// Lines whose voice is not made yet.
    missing: u64,
    first_missing: String,
    /// Lines that start later than they should, because the one before is still heard.
    shifted: u64,
}

/// The outcome of the last export, for the script that it belongs to.
#[derive(Serialize, Deserialize)]
struct Data {
    script: String,
    text: Text,
}

struct AudioExport;

impl Guest for AudioExport {
    fn describe() -> Manifest {
        Manifest {
            id: "viiiv.audio-export".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::BuiltIn,
            namespace: NAMESPACE.into(),
            surfaces: vec![Surface::ExportTarget],
            capabilities: vec![Capability::ReadVoices],
            shortcuts: vec![Shortcut {
                name: "export".into(),
                title: texts::export_audio(),
                description: Some(texts::last_options()),
                keys: Some("Mod+Shift+A".into()),
                when: When::Script,
                surface: Surface::ExportTarget,
                action: EXPORT.into(),
            }],
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
        let Subject::Script(script) = view.subject else {
            return nodes;
        };
        let options = Options::of(&context);
        let gap = UiKind::Slider(Slider {
            slot: GAP.into(),
            value: f64::from(options.gap_ms) / 1_000.0,
            fallback: DEFAULT_GAP_SECONDS,
            min: 0.0,
            max: MAX_GAP_SECONDS,
        });
        let skip = UiKind::Switch(Switch {
            slot: SKIP.into(),
            label: texts::skip(),
            value: options.skip,
        });
        let label = UiKind::Text(texts::gap());
        nodes.extend([
            node("spacing", Some("root"), UiKind::Stack(Direction::Row)),
            node("spacing-label", Some("spacing"), label),
            node(GAP, Some("spacing"), gap),
            node("sampling", Some("root"), UiKind::Stack(Direction::Row)),
            node("rate-label", Some("sampling"), UiKind::Text(texts::rate())),
            node(RATE, Some("sampling"), rates(options.rate)),
            node(SKIP, Some("root"), skip),
            button(EXPORT, "root", texts::export()),
        ]);
        let data = context.data.as_deref();
        let result: Option<Data> = data.and_then(|data| serde_json::from_str(data).ok());
        if let Some(result) = result.filter(|result| result.script == script.id) {
            nodes.push(node("result", Some("root"), UiKind::Text(result.text)));
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, Text> {
        let mut options = Options::of(&context);
        match event {
            Event::Action(Action { view, action }) => match (action.as_str(), view.subject) {
                (EXPORT, Subject::Script(script)) => start(script, options),
                _ => Err(unknown_action(&action)),
            },
            Event::SlotChanged(SlotChange { slot, value, .. }) => {
                match (slot.as_str(), value) {
                    (GAP, SlotValue::Number(seconds)) => options.gap_ms = to_ms(seconds),
                    (GAP, SlotValue::Unset) => options.gap_ms = to_ms(DEFAULT_GAP_SECONDS),
                    (SKIP, SlotValue::Boolean(skip)) => options.skip = skip,
                    (RATE, SlotValue::Unset) => options.rate = None,
                    (RATE, SlotValue::Text(rate)) if rate == SAME_RATE => options.rate = None,
                    (RATE, SlotValue::Text(rate)) => {
                        let rate = rate.parse().ok().filter(|rate| RATES.contains(rate));
                        options.rate = Some(rate.ok_or_else(|| unknown_input(&slot))?);
                    }
                    _ => return Err(unknown_input(&slot)),
                }
                let value = serde_json::to_string(&options).map_err(unreadable)?;
                let value = Some(value);
                Ok(vec![Request::WriteExt(ExtWrite { row: None, value })])
            }
            Event::JobFinished(result) => finish(result),
            Event::Export(rows) => Ok(vec![Request::ExportPart(export(rows)?)]),
            Event::Rows(_) | Event::Check(_) | Event::Checked(_) => Ok(Vec::new()),
        }
    }
}

fn rates(rate: Option<u32>) -> UiKind {
    let same = Choice {
        value: SAME_RATE.into(),
        label: texts::same_rate(),
    };
    let rates = RATES.map(|rate| Choice {
        value: rate.to_string(),
        label: texts::hertz(rate),
    });
    UiKind::Select(Select {
        slot: RATE.into(),
        value: Some(rate.map_or_else(|| SAME_RATE.into(), |rate| rate.to_string())),
        options: [same].into_iter().chain(rates).collect(),
    })
}

fn start(script: Script, options: Options) -> Result<Vec<Request>, Text> {
    let file = format!("{}.wav", script.name);
    let script = script.id;
    let options = serde_json::to_string(&ExportOptions { script, options });
    Ok(vec![Request::StartJob(Job {
        // The result names no file otherwise.
        id: file.clone(),
        row: None,
        task: Task::Export(ExportCall {
            file,
            options: options.map_err(unreadable)?,
        }),
    })])
}

fn export(step: ExportRows) -> Result<ExportPart, Text> {
    let options: ExportOptions = serde_json::from_str(&step.options).map_err(unreadable)?;
    let ExportOptions { script, options } = options;
    let mut progress: Progress = match &step.state {
        Some(state) => serde_json::from_str(state).map_err(unreadable)?,
        None => Progress {
            script,
            ..Progress::default()
        },
    };
    let mut pieces = Vec::new();
    for row in step.rows {
        progress.add(row, &options, &mut pieces)?;
    }
    let mut head = Vec::new();
    if step.is_last {
        head = progress.end(&options)?;
        if progress.length % 2 == 1 {
            pieces.push(Piece::Zeros(1));
        }
    }
    let state = serde_json::to_string(&progress).map_err(unreadable)?;
    Ok(ExportPart {
        pieces,
        state: Some(state),
        head,
    })
}

impl Progress {
    fn add(
        &mut self,
        ExportRow { row, voice }: ExportRow,
        options: &Options,
        pieces: &mut Vec<Piece>,
    ) -> Result<(), Text> {
        if row.kind == RowKind::Section || row.text.trim().is_empty() {
            return Ok(());
        }
        let shown = || row.text.chars().take(MAX_SHOWN_CHARS).collect::<String>();
        let file = match voice {
            Voice::None => {
                self.voiceless += 1;
                return Ok(());
            }
            Voice::Missing => {
                if self.missing == 0 {
                    self.first_missing = shown();
                }
                self.missing += 1;
                return Ok(());
            }
            Voice::Ready(file) => file,
        };
        let wav = wav::parse(&file.head, file.size).ok_or_else(|| texts::not_wav(&shown()))?;
        let other_format = || texts::other_format(&shown());
        let format = match &mut self.format {
            Some(format) => format,
            empty => {
                let format = match options.rate {
                    Some(rate) => wav.format.at_rate(rate).ok_or_else(other_format)?,
                    None => wav.format.clone(),
                };
                empty.insert(format)
            }
        };
        let (convert, length) = if format.fits(&wav.format) {
            (None, wav.length)
        } else {
            let convert = wav.format.conversion_to(format).ok_or_else(other_format)?;
            let frames = u128::from(wav.length / wav.format.frame());
            let frames = (frames * u128::from(format.rate())).div_ceil(wav.format.rate().into());
            let length = frames * u128::from(format.frame());
            (
                Some(convert),
                u64::try_from(length).map_err(|_| texts::too_long())?,
            )
        };
        let start = match row.time.start_ms {
            Some(start) => format.bytes_until(start),
            None if self.written == 0 => Some(self.length),
            None => format
                .bytes_until(options.gap_ms)
                .and_then(|gap| self.length.checked_add(gap)),
        };
        let start = start.ok_or_else(texts::too_long)?;
        self.shifted += u64::from(start < self.length);
        let silence = start.saturating_sub(self.length);
        if silence > 0 {
            pieces.push(Piece::Zeros(silence));
        }
        pieces.push(Piece::Voice(VoiceSlice {
            row: row.id,
            offset: wav.offset,
            length: wav.length,
            convert,
        }));
        let end = self.length.max(start).checked_add(length);
        self.length = end.ok_or_else(texts::too_long)?;
        self.written += 1;
        Ok(())
    }

    /// The header, now that the length is known.
    fn end(&self, options: &Options) -> Result<Vec<u8>, Text> {
        if self.missing > 0 && !options.skip {
            return Err(texts::missing(self.missing, &self.first_missing));
        }
        let format = self.format.as_ref();
        let format = format.ok_or_else(texts::no_audio)?;
        let head = header(format, self.length);
        head.ok_or_else(texts::too_long)
    }
}

fn finish(JobResult { id, output, .. }: JobResult) -> Result<Vec<Request>, Text> {
    let progress: Progress = serde_json::from_str(&output?).map_err(|_| texts::bad_result())?;
    let text = texts::exported(&progress, &id);
    let script = progress.script;
    let data = serde_json::to_string(&Data { script, text }).map_err(unreadable)?;
    Ok(vec![Request::WriteData(Some(data))])
}

viiiv_plugin::export!(AudioExport);

#[cfg(test)]
mod tests;
