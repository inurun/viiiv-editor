mod speakers;
mod voice;

use serde_json::Value;
use viiiv_plugin::{
    Audio, Button, Canvas, Capability, Choice, Direction, Endpoint, Event, ExtWrite, Guest,
    HttpCall, Job, JobResult, Manifest, Method, Request, Route, Row, RowKind, Select, SlotChange,
    SlotValue, Task, Tier, UiKind, UiNode,
};

use speakers::{Speaker, styles};
use voice::{MAX_PITCH, MIN_PITCH, NAMESPACE, Reading, Voice, is_query};

const ENGINE: &str = "engine";
const DEFAULT_ORIGIN: &str = "http://127.0.0.1:50021";

const LIST_SPEAKERS: &str = "speakers";
const READ: &str = "read";
const SYNTHESIZE: &str = "synthesize";
const RESET: &str = "reset";
const STYLE: &str = "style";
const PITCH: &str = "pitch";

/// Together within the limit of a tree.
const MAX_BARS: usize = 1_000;
const MAX_STYLES: usize = 999;

struct Voicevox;

impl Guest for Voicevox {
    fn describe() -> Manifest {
        let routes = vec![
            route(Method::Get, "/speakers"),
            route(Method::Post, "/audio_query"),
            route(Method::Post, "/synthesis"),
        ];
        Manifest {
            id: "viiiv.voicevox".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::Official,
            namespace: NAMESPACE.into(),
            capabilities: vec![Capability::ConnectHttp(Endpoint {
                name: ENGINE.into(),
                origin: DEFAULT_ORIGIN.into(),
                routes,
            })],
        }
    }

    fn render(row: Row, data: Option<String>) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
        if row.kind == RowKind::Section {
            return nodes;
        }
        nodes.push(node("voice", Some("root"), UiKind::Stack(Direction::Row)));
        let voice = Voice::of(&row);
        let speakers = data.and_then(|data| Speaker::parse(&data).ok());
        let list_label = if speakers.is_some() {
            "話者一覧を更新"
        } else {
            "話者一覧を取得"
        };
        if speakers.is_some() || voice.is_some() {
            let style = voice.as_ref().map(|voice| voice.style);
            let select = select(&speakers.unwrap_or_default(), style);
            nodes.push(node(STYLE, Some("voice"), select));
        }
        nodes.push(button(LIST_SPEAKERS, "voice", list_label));

        let Some(voice) = voice.filter(|_| !row.text.trim().is_empty()) else {
            return nodes;
        };
        if voice.is_outdated(&row.text) {
            let note = "台詞か話者が変わったので、読みを取り直してください";
            nodes.push(node("outdated", Some("root"), UiKind::Text(note.into())));
        }
        match voice.current(&row.text) {
            Some(reading) => nodes.extend(show(&reading)),
            None => nodes.push(button(READ, "root", "読みを取得")),
        }
        nodes
    }

    fn update(event: Event, _data: Option<String>) -> Result<Vec<Request>, String> {
        match event {
            Event::Action(event) => match event.action.as_str() {
                LIST_SPEAKERS => Ok(vec![list_speakers()]),
                READ => {
                    let voice = Voice::of(&event.row).ok_or("話者を選んでください")?;
                    Ok(vec![read(&event.row, voice.style)])
                }
                SYNTHESIZE => Ok(vec![synthesize(&event.row, &current(&event.row)?)]),
                RESET => {
                    let mut reading = current(&event.row)?;
                    reading.reset();
                    Ok(vec![write(&event.row, Some(&reading.into()))?])
                }
                action => Err(format!("不明な操作です：{action}")),
            },
            Event::SlotChanged(change) => match change.slot.as_str() {
                STYLE => assign(&change),
                PITCH => edit(&change),
                slot => Err(format!("不明な入力です：{slot}")),
            },
            Event::JobFinished(result) => finish(result),
            Event::Rows(_) => Ok(Vec::new()),
        }
    }
}

fn select(speakers: &[Speaker], style: Option<u32>) -> UiKind {
    let mut styles = styles(speakers);
    styles.truncate(MAX_STYLES);
    if let Some(style) = style.filter(|style| styles.iter().all(|(id, _)| id != style)) {
        styles.push((style, format!("一覧にない話者（{style}）")));
    }
    let option = |(id, label): (u32, String)| Choice {
        value: id.to_string(),
        label,
    };
    UiKind::Select(Select {
        slot: STYLE.into(),
        value: style.map(|style| style.to_string()),
        options: styles.into_iter().map(option).collect(),
    })
}

fn show(reading: &Reading) -> Vec<UiNode> {
    let first = |mut values: Vec<f64>| {
        values.truncate(MAX_BARS);
        values
    };
    let mut labels = reading.labels();
    let is_cut = labels.len() > MAX_BARS;
    labels.truncate(MAX_BARS);
    let mut nodes = Vec::new();
    if !labels.is_empty() {
        let canvas = UiKind::Canvas(Canvas {
            slot: PITCH.into(),
            values: first(reading.pitches()),
            fallback: first(reading.original()),
            labels,
            min: MIN_PITCH,
            max: MAX_PITCH,
        });
        nodes.push(node(PITCH, Some("root"), canvas));
    }
    if is_cut {
        let note = format!("先頭の {MAX_BARS} モーラだけを表示しています");
        nodes.push(node("cut", Some("root"), UiKind::Text(note)));
    }
    let audio = UiKind::Audio(Audio {
        label: "再生".into(),
        artifact: reading.artifact(),
        action: SYNTHESIZE.into(),
    });
    nodes.push(node(
        "controls",
        Some("root"),
        UiKind::Stack(Direction::Row),
    ));
    nodes.push(node("audio", Some("controls"), audio));
    if reading.is_edited() {
        nodes.push(button(RESET, "controls", "抑揚を戻す"));
    }
    nodes
}

fn assign(change: &SlotChange) -> Result<Vec<Request>, String> {
    let row = &change.row;
    let style = match &change.value {
        SlotValue::Unset => return Ok(vec![write(row, None)?]),
        SlotValue::Text(style) => style.parse().ok(),
        SlotValue::Number(_) | SlotValue::Numbers(_) => None,
    };
    let style = style.ok_or("話者の番号が正しくありません")?;
    let mut requests = vec![write(row, Some(&Voice::assign(row, style)))?];
    if !row.text.trim().is_empty() {
        requests.push(read(row, style));
    }
    Ok(requests)
}

fn edit(change: &SlotChange) -> Result<Vec<Request>, String> {
    let mut reading = current(&change.row)?;
    match &change.value {
        SlotValue::Unset => reading.reset(),
        SlotValue::Numbers(values) if values.len() == reading.labels().len().min(MAX_BARS) => {
            reading.edit(values);
        }
        _ => return Err("抑揚の数が読みと合いません".into()),
    }
    Ok(vec![write(&change.row, Some(&reading.into()))?])
}

fn finish(JobResult { id, row, output }: JobResult) -> Result<Vec<Request>, String> {
    let output =
        output.map_err(|reason| format!("VOICEVOX Engine に頼めませんでした：{reason}"))?;
    let unexpected = || "VOICEVOX Engine の応答を読めませんでした".to_owned();
    match (id.as_str(), row) {
        (LIST_SPEAKERS, _) => {
            let speakers = Speaker::parse(&output).map_err(|_| unexpected())?;
            let data = serde_json::to_string(&speakers).map_err(|error| error.to_string())?;
            Ok(vec![Request::WriteData(Some(data))])
        }
        (READ, Some(row)) => {
            let query: Value = serde_json::from_str(&output).map_err(|_| unexpected())?;
            let voice = Voice::of(&row).filter(|_| is_query(&query));
            let voice = voice.ok_or_else(unexpected)?.read(row.text.clone(), query);
            Ok(vec![write(&row, Some(&voice))?])
        }
        _ => Ok(Vec::new()),
    }
}

fn current(row: &Row) -> Result<Reading, String> {
    let reading = Voice::of(row).and_then(|voice| voice.current(&row.text));
    reading.ok_or_else(|| "先に読みを取得してください".to_owned())
}

fn list_speakers() -> Request {
    let call = HttpCall {
        endpoint: ENGINE.into(),
        route: route(Method::Get, "/speakers"),
        query: Vec::new(),
        body: None,
        save_as: None,
    };
    start(LIST_SPEAKERS, None, call)
}

fn read(row: &Row, style: u32) -> Request {
    let call = HttpCall {
        endpoint: ENGINE.into(),
        route: route(Method::Post, "/audio_query"),
        query: vec![
            ("text".into(), row.text.clone()),
            ("speaker".into(), style.to_string()),
        ],
        body: None,
        save_as: None,
    };
    start(READ, Some(row), call)
}

fn synthesize(row: &Row, reading: &Reading) -> Request {
    let call = HttpCall {
        endpoint: ENGINE.into(),
        route: route(Method::Post, "/synthesis"),
        query: vec![("speaker".into(), reading.style().to_string())],
        body: Some(reading.query()),
        save_as: Some(reading.artifact()),
    };
    start(SYNTHESIZE, Some(row), call)
}

fn start(id: &str, row: Option<&Row>, call: HttpCall) -> Request {
    Request::StartJob(Job {
        id: id.into(),
        row: row.map(|row| row.id),
        task: Task::SendHttp(call),
    })
}

fn write(row: &Row, voice: Option<&Voice>) -> Result<Request, String> {
    let value = voice.map(serde_json::to_string).transpose();
    Ok(Request::WriteExt(ExtWrite {
        row: row.id,
        value: value.map_err(|error| error.to_string())?,
    }))
}

fn route(method: Method, path: &str) -> Route {
    Route {
        method,
        path: path.into(),
    }
}

fn node(id: &str, parent: Option<&str>, kind: UiKind) -> UiNode {
    UiNode {
        id: id.into(),
        parent: parent.map(Into::into),
        kind,
    }
}

fn button(action: &str, parent: &str, label: &str) -> UiNode {
    let kind = UiKind::Button(Button {
        label: label.into(),
        action: action.into(),
    });
    node(action, Some(parent), kind)
}

viiiv_plugin::export!(Voicevox);

#[cfg(test)]
mod tests;
