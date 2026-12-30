use viiiv_plugin::{Row, Time, VoiceFile};

use super::wav::tests::wav;
use super::*;

fn line(id: u64, start_ms: Option<u32>, voice: Voice) -> ExportRow {
    let time = Time {
        start_ms,
        end_ms: None,
    };
    ExportRow {
        row: Row {
            id,
            kind: RowKind::Line,
            text: format!("line{id}"),
            time,
            ext: Vec::new(),
        },
        voice,
    }
}

/// At 1,000 samples a second, so a millisecond has two bytes.
fn ready(ms: usize) -> Voice {
    voice(&wav(1_000, ms))
}

fn voice(file: &[u8]) -> Voice {
    Voice::Ready(VoiceFile {
        name: "a.wav".into(),
        size: file.len() as u64,
        head: file[..file.len().min(512)].to_vec(),
    })
}

fn exported(
    skip: bool,
    steps: Vec<Vec<ExportRow>>,
) -> Result<(Vec<u8>, Vec<Piece>, Progress), Text> {
    let options = Options { gap_ms: 100, skip };
    let script = "main".into();
    let options = serde_json::to_string(&ExportOptions { script, options }).unwrap();
    let (mut head, mut pieces, mut state) = (Vec::new(), Vec::new(), None);
    let last = steps.len() - 1;
    for (at, rows) in steps.into_iter().enumerate() {
        let part = export(ExportRows {
            options: options.clone(),
            state,
            rows,
            is_last: at == last,
        })?;
        pieces.extend(part.pieces);
        head = part.head;
        state = part.state;
    }
    let progress = serde_json::from_str(&state.unwrap()).unwrap();
    Ok((head, pieces, progress))
}

/// Row and length of each voice. Silence has row 0.
fn plan(pieces: &[Piece]) -> Vec<(u64, u64)> {
    let plan = pieces.iter().map(|piece| match piece {
        Piece::Zeros(count) => (0, *count),
        Piece::Voice(voice) => {
            assert_eq!(voice.offset, 44);
            (voice.row, voice.length)
        }
        Piece::Text(text) => panic!("{text}"),
    });
    plan.collect()
}

#[test]
fn voices_are_heard_at_their_start_or_one_after_the_other() {
    let steps = vec![
        vec![line(1, None, ready(50)), line(2, None, ready(10))],
        vec![
            line(3, Some(500), ready(100)),
            line(4, Some(550), ready(10)),
        ],
    ];
    let (head, pieces, progress) = exported(false, steps).unwrap();
    assert_eq!(
        plan(&pieces),
        [(1, 100), (0, 200), (2, 20), (0, 680), (3, 200), (4, 20)]
    );
    assert_eq!(progress.shifted, 1);
    assert_eq!(progress.length, 1_220);
    assert_eq!(head.len(), 44);
    assert_eq!(head[40..], 1_220_u32.to_le_bytes());
}

#[test]
fn a_missing_voice_stops_the_export_or_is_skipped() {
    let steps = || {
        let voiceless = line(2, None, Voice::None);
        vec![
            vec![line(1, None, Voice::Missing), voiceless],
            vec![line(3, None, ready(1))],
        ]
    };
    let error = exported(false, steps()).err().unwrap();
    let error = error.get("en");
    assert!(
        error.contains("1 line") && error.contains("line1"),
        "{error}"
    );
    let (_, pieces, progress) = exported(true, steps()).unwrap();
    assert_eq!(plan(&pieces), [(3, 2)]);

    let result = JobResult {
        id: "main.wav".into(),
        row: None,
        output: Ok(serde_json::to_string(&progress).unwrap()),
    };
    let requests = finish(result).unwrap();
    let [Request::WriteData(Some(data))] = &requests[..] else {
        panic!("{requests:?}");
    };
    for part in [
        "Exported 1 line to exports/main.wav",
        "1 line left out",
        "1 line skipped",
        "1 行を exports/main.wav に書き出しました",
        "1 行は音声がないため飛ばしました",
    ] {
        assert!(data.contains(part), "{data}");
    }
}

#[test]
fn nothing_to_hear_and_voices_that_do_not_fit_are_explained() {
    for rows in [Vec::new(), vec![line(1, None, Voice::None)]] {
        assert!(
            exported(true, vec![rows])
                .err()
                .unwrap()
                .get("en")
                .contains("No audio")
        );
    }
    let other = line(2, None, voice(&wav(2_000, 1)));
    let error = exported(false, vec![vec![line(1, None, ready(1)), other]]);
    assert!(error.err().unwrap().get("en").contains("format"));
    let error = exported(false, vec![vec![line(1, None, voice(b"OggS"))]]);
    assert!(error.err().unwrap().get("en").contains("WAV"));
    let late = line(1, Some(u32::MAX), ready(1));
    assert!(
        exported(false, vec![vec![late]])
            .err()
            .unwrap()
            .get("en")
            .contains("4 GB")
    );
}

#[test]
fn the_options_are_kept_in_the_script() {
    let change = |slot: &str, value| -> Result<String, Text> {
        let view = View {
            surface: Surface::ExportTarget,
            subject: Subject::None,
        };
        let slot = slot.into();
        let event = Event::SlotChanged(SlotChange { view, slot, value });
        let context = Context {
            data: None,
            settings: Vec::new(),
        };
        match AudioExport::update(event, context)?.pop() {
            Some(Request::WriteExt(ExtWrite { row: None, value })) => Ok(value.unwrap()),
            other => panic!("{other:?}"),
        }
    };
    let gap = change(GAP, SlotValue::Number(9.0));
    assert_eq!(gap.unwrap(), r#"{"gap_ms":5000,"skip":false}"#);
    let skip = change(SKIP, SlotValue::Boolean(true));
    assert_eq!(skip.unwrap(), r#"{"gap_ms":300,"skip":true}"#);
    assert!(change(GAP, SlotValue::Text(String::new())).is_err());
}
