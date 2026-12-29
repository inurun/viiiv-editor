mod wav;

use serde::{Deserialize, Serialize};
use viiiv_plugin::{
    Action, Capability, Context, Direction, Event, ExportCall, ExportPart, ExportRow, ExportRows,
    ExtWrite, Guest, Job, JobResult, Manifest, Piece, Request, RowKind, Script, Slider, SlotChange,
    SlotValue, Subject, Surface, Switch, Task, Tier, UiKind, UiNode, View, Voice, VoiceSlice,
    button, ext_of, node,
};

use wav::{Format, header};

const NAMESPACE: &str = "audio-export";
const EXPORT: &str = "export";
const GAP: &str = "gap";
const SKIP: &str = "skip";
const DEFAULT_GAP_SECONDS: f64 = 0.3;
const MAX_GAP_SECONDS: f64 = 5.0;
const MAX_SHOWN_CHARS: usize = 20;
const TOO_LONG: &str = "4 GB を超えるので WAV にできません";

/// How this script is exported.
#[derive(Clone, Serialize, Deserialize)]
struct Options {
    /// Between two lines if the second has no start.
    gap_ms: u32,
    /// Leaves out lines whose voice is not made instead of refusing the export.
    skip: bool,
}

impl Options {
    fn of(context: &Context) -> Self {
        let ext = ext_of(&context.settings, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or(Self {
                gap_ms: to_ms(DEFAULT_GAP_SECONDS),
                skip: false,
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
    text: String,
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
            label: "声がまだない行を飛ばす".into(),
            value: options.skip,
        });
        let label = UiKind::Text("時刻のない行の前に空ける秒数".into());
        nodes.extend([
            node("spacing", Some("root"), UiKind::Stack(Direction::Row)),
            node("spacing-label", Some("spacing"), label),
            node(GAP, Some("spacing"), gap),
            node(SKIP, Some("root"), skip),
            button(EXPORT, "root", "WAV を書き出す"),
        ]);
        let data = context.data.as_deref();
        let result: Option<Data> = data.and_then(|data| serde_json::from_str(data).ok());
        if let Some(result) = result.filter(|result| result.script == script.id) {
            nodes.push(node("result", Some("root"), UiKind::Text(result.text)));
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, String> {
        let mut options = Options::of(&context);
        match event {
            Event::Action(Action { view, action }) => match (action.as_str(), view.subject) {
                (EXPORT, Subject::Script(script)) => start(script, options),
                _ => Err(format!("不明な操作です：{action}")),
            },
            Event::SlotChanged(SlotChange { slot, value, .. }) => {
                match (slot.as_str(), value) {
                    (GAP, SlotValue::Number(seconds)) => options.gap_ms = to_ms(seconds),
                    (GAP, SlotValue::Unset) => options.gap_ms = to_ms(DEFAULT_GAP_SECONDS),
                    (SKIP, SlotValue::Boolean(skip)) => options.skip = skip,
                    _ => return Err(format!("不明な入力です：{slot}")),
                }
                let value = serde_json::to_string(&options).map_err(|error| error.to_string())?;
                let value = Some(value);
                Ok(vec![Request::WriteExt(ExtWrite { row: None, value })])
            }
            Event::JobFinished(result) => finish(result),
            Event::Export(rows) => Ok(vec![Request::ExportPart(export(rows)?)]),
            Event::Rows(_) => Ok(Vec::new()),
        }
    }
}

fn start(script: Script, options: Options) -> Result<Vec<Request>, String> {
    let file = format!("{}.wav", script.name);
    let script = script.id;
    let options = serde_json::to_string(&ExportOptions { script, options });
    Ok(vec![Request::StartJob(Job {
        // The result names no file otherwise.
        id: file.clone(),
        row: None,
        task: Task::Export(ExportCall {
            file,
            options: options.map_err(|error| error.to_string())?,
        }),
    })])
}

fn export(step: ExportRows) -> Result<ExportPart, String> {
    let options: ExportOptions =
        serde_json::from_str(&step.options).map_err(|error| error.to_string())?;
    let ExportOptions { script, options } = options;
    let mut progress: Progress = match &step.state {
        Some(state) => serde_json::from_str(state).map_err(|error| error.to_string())?,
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
    let state = serde_json::to_string(&progress).map_err(|error| error.to_string())?;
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
    ) -> Result<(), String> {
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
        let wav = wav::parse(&file.head, file.size)
            .ok_or_else(|| format!("「{}」の声は、つなげられる WAV ではありません", shown()))?;
        let format = self.format.get_or_insert_with(|| wav.format.clone());
        if !format.fits(&wav.format) {
            return Err(format!(
                "「{}」の声は、ほかの行と音声の形式（サンプリング周波数など）が違うのでつなげられません",
                shown()
            ));
        }
        let start = match row.time.start_ms {
            Some(start) => format.bytes_until(start),
            None if self.written == 0 => Some(self.length),
            None => format
                .bytes_until(options.gap_ms)
                .and_then(|gap| self.length.checked_add(gap)),
        };
        let start = start.ok_or(TOO_LONG)?;
        self.shifted += u64::from(start < self.length);
        let silence = start.saturating_sub(self.length);
        if silence > 0 {
            pieces.push(Piece::Zeros(silence));
        }
        pieces.push(Piece::Voice(VoiceSlice {
            row: row.id,
            offset: wav.offset,
            length: wav.length,
        }));
        let end = self.length.max(start).checked_add(wav.length);
        self.length = end.ok_or(TOO_LONG)?;
        self.written += 1;
        Ok(())
    }

    /// The header, now that the length is known.
    fn end(&self, options: &Options) -> Result<Vec<u8>, String> {
        if self.missing > 0 && !options.skip {
            return Err(format!(
                "声がまだない行が {} 行あります（最初は「{}」）。声を作るか、飛ばす設定にしてください",
                self.missing, self.first_missing
            ));
        }
        let format = self.format.as_ref();
        let format = format.ok_or("書き出せる声がありません。先に行の声を作ってください")?;
        let head = header(format, self.length);
        head.ok_or_else(|| TOO_LONG.into())
    }
}

fn finish(JobResult { id, output, .. }: JobResult) -> Result<Vec<Request>, String> {
    let progress: Progress =
        serde_json::from_str(&output?).map_err(|_| "結果を読めませんでした".to_owned())?;
    let mut text = format!(
        "{} 行の声を exports/{id} に書き出しました",
        progress.written
    );
    for (count, note) in [
        (progress.voiceless, "は話者に声がないので入っていません"),
        (progress.missing, "は声がまだないので飛ばしました"),
        (
            progress.shifted,
            "は前の声と重なるので、その後ろにずらしました",
        ),
    ] {
        if count > 0 {
            text.push_str(&format!("。{count} 行{note}"));
        }
    }
    let script = progress.script;
    let data = serde_json::to_string(&Data { script, text }).map_err(|error| error.to_string())?;
    Ok(vec![Request::WriteData(Some(data))])
}

viiiv_plugin::export!(AudioExport);

#[cfg(test)]
mod tests;
