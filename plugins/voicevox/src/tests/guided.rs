use std::f64::consts::LN_2;

use super::*;
use crate::prosody::NAMESPACE as PROSODY;

const SEMITONE: f64 = LN_2 / 12.0;
const LINE: &str = "箸を、持つ";

/// Four moras in two phrases, and the third has no voice.
fn prosody() -> Value {
    json!({
        "id": "a",
        "text": LINE,
        "phrases": [
            {
                "moras": [
                    { "text": "ハ", "consonant": "h", "vowel": "a", "length": 0.3, "log_f0": 5.2 },
                    { "text": "オ", "vowel": "o", "length": 0.1, "log_f0": 5.4 },
                ],
                "accent": 1,
                "is_paused": true,
                "pause": 0.42,
            },
            {
                "moras": [
                    { "text": "ツ", "consonant": "ts", "vowel": "u", "length": 0.2 },
                    { "text": "モ", "consonant": "m", "vowel": "o", "length": 0.15, "log_f0": 5.6 },
                ],
                "accent": 2,
                "is_question": true,
            },
        ],
    })
}

/// The answer of the engine to the reading of `prosody`.
fn phrases() -> Value {
    json!([
        {
            "moras": [
                { "text": "ハ", "consonant": "h", "consonant_length": 0.05, "vowel": "a", "vowel_length": 0.1, "pitch": 5.9 },
                { "text": "オ", "consonant": null, "consonant_length": null, "vowel": "o", "vowel_length": 0.12, "pitch": 5.7 },
            ],
            "accent": 1,
            "pause_mora": { "text": "、", "consonant": null, "consonant_length": null, "vowel": "pau", "vowel_length": 0.3, "pitch": 0.0 },
            "is_interrogative": false,
        },
        {
            "moras": [
                { "text": "ツ", "consonant": "ts", "consonant_length": 0.08, "vowel": "u", "vowel_length": 0.08, "pitch": 5.5 },
                { "text": "モ", "consonant": "m", "consonant_length": 0.03, "vowel": "o", "vowel_length": 0.12, "pitch": 5.8 },
            ],
            "accent": 2,
            "pause_mora": null,
            "is_interrogative": true,
        },
    ])
}

fn own_query() -> Value {
    json!({ "accent_phrases": [{ "moras": [{ "text": "ハ", "pitch": 5.0 }] }], "speedScale": 1.0 })
}

fn line(voice: Option<String>, prosody: &Value) -> Row {
    let mut row = row(LINE, voice);
    row.ext.push(Ext {
        namespace: PROSODY.into(),
        auto: false,
        value: json!({ "prosody": prosody }).to_string(),
    });
    row
}

fn applied(prosody: &Value, phrases: Value) -> Option<Value> {
    Prosody::of(&line(None, prosody)).unwrap().apply(phrases)
}

fn pitches(prosody: &Value) -> Vec<f64> {
    let phrases = applied(prosody, phrases()).unwrap();
    let moras = phrases.as_array().unwrap().iter();
    let moras = moras.flat_map(|phrase| phrase["moras"].as_array().unwrap());
    moras.map(|mora| mora["pitch"].as_f64().unwrap()).collect()
}

fn assert_near(found: &[f64], expected: &[f64]) {
    let is_near = |(a, b): (&f64, &f64)| (a - b).abs() < 1e-4;
    let is_same = found.len() == expected.len() && found.iter().zip(expected).all(is_near);
    assert!(is_same, "{found:?} is not {expected:?}");
}

fn finish(id: &str, row: &Row, output: &Value) -> Result<Vec<Request>, Text> {
    let result = JobResult {
        id: id.into(),
        row: Some(row.clone()),
        output: Ok(output.to_string()),
    };
    Voicevox::update(Event::JobFinished(result), context(None))
}

/// What starts after the write, if anything.
fn started(requests: &[Request]) -> Option<(&str, &HttpCall)> {
    requests.iter().find_map(|request| match request {
        Request::StartJob(Job {
            id,
            task: Task::SendHttp(call),
            ..
        }) => Some((id.as_str(), call)),
        _ => None,
    })
}

fn guided(prosody: &Value) -> Row {
    let read = finish(READ, &line(Some(assigned(3)), prosody), &own_query());
    let read = line(Some(written(read.unwrap())), prosody);
    let requests = finish(GUIDE, &read, &phrases()).unwrap();
    line(Some(written(requests)), prosody)
}

fn heard(row: &Row) -> Option<Value> {
    let requests = press(row.clone(), SYNTHESIZE).unwrap();
    let (id, call) = started(&requests)?;
    (id == SYNTHESIZE).then(|| serde_json::from_str(call.body.as_ref().unwrap()).unwrap())
}

#[test]
fn the_engine_is_asked_about_the_reading_of_the_cloud() {
    let prosody = Prosody::of(&line(None, &prosody())).unwrap();
    let reading: Value = serde_json::from_str(&prosody.reading()).unwrap();
    assert_eq!(reading[0]["accent"], 1);
    assert_eq!(reading[0]["pause_mora"]["vowel"], "pau");
    assert_eq!(reading[0]["is_interrogative"], false);
    assert_eq!(reading[1]["pause_mora"], Value::Null);
    assert_eq!(reading[1]["is_interrogative"], true);
    let mora = json!({
        "text": "オ", "consonant": null, "consonant_length": null,
        "vowel": "o", "vowel_length": 0.0, "pitch": 0.0,
    });
    assert_eq!(reading[0]["moras"][1], mora);
    assert_eq!(reading[0]["moras"][0]["consonant_length"], 0.0);
}

#[test]
fn a_mora_gets_the_length_and_keeps_the_share_of_its_consonant() {
    let phrases = applied(&prosody(), phrases()).unwrap();
    let mora = |phrase: usize, mora: usize| phrases[phrase]["moras"][mora].clone();
    assert_eq!(mora(0, 0)["consonant_length"], 0.1);
    assert_eq!(mora(0, 0)["vowel_length"], 0.2);
    assert_eq!(mora(0, 1)["consonant_length"], Value::Null);
    assert_eq!(mora(0, 1)["vowel_length"], 0.1);
    assert_eq!(mora(1, 0)["consonant_length"], 0.1);
    assert_eq!(mora(1, 1)["consonant_length"], 0.03);
}

#[test]
fn a_length_out_of_range_or_a_mora_without_one_is_still_heard() {
    let mut prosody = prosody();
    prosody["phrases"][0]["moras"][0]["length"] = json!(0.0);
    prosody["phrases"][0]["moras"][1]["length"] = json!(9.0);
    let mut answer = phrases();
    answer[0]["moras"][0]["consonant_length"] = json!(0.0);
    answer[0]["moras"][0]["vowel_length"] = json!(0.0);
    let phrases = applied(&prosody, answer).unwrap();
    assert_eq!(phrases[0]["moras"][0]["consonant_length"], 0.0);
    assert_eq!(phrases[0]["moras"][0]["vowel_length"], 0.02);
    assert_eq!(phrases[0]["moras"][1]["vowel_length"], 1.0);
}

#[test]
fn a_pause_is_as_long_as_measured() {
    let pause = |prosody: &Value, phrase: usize| {
        let phrases = applied(prosody, phrases()).unwrap();
        phrases[phrase]["pause_mora"]["vowel_length"].as_f64()
    };
    let mut prosody = prosody();
    assert_eq!(pause(&prosody, 0), Some(0.42));
    prosody["phrases"][0]["pause"] = json!(30.0);
    assert_eq!(pause(&prosody, 0), Some(2.0));
    prosody["phrases"][0]["pause"] = json!(0.0);
    assert_eq!(pause(&prosody, 0), Some(0.05));
    prosody["phrases"][0]["pause"] = Value::Null;
    assert_eq!(pause(&prosody, 0), Some(0.3));
    prosody["phrases"][1]["pause"] = json!(0.5);
    assert_eq!(pause(&prosody, 1), None);

    prosody["phrases"][0]["pause"] = json!(0.5);
    let mut answer = phrases();
    answer[0]["pause_mora"] = Value::Null;
    let phrases = applied(&prosody, answer).unwrap();
    assert_eq!(phrases[0]["pause_mora"]["vowel"], "pau");
    assert_eq!(phrases[0]["pause_mora"]["vowel_length"], 0.5);
}

/// The means of the voiced moras are 5.8 in the engine and 5.4 in the cloud.
#[test]
fn the_pitch_has_the_shape_of_the_cloud_at_the_height_of_the_voice() {
    assert_near(&pitches(&prosody()), &[5.6, 5.8, 5.65, 6.0]);
}

#[test]
fn a_style_moves_the_whole_line_but_never_far() {
    let moved = |semitones: f64| {
        let mut prosody = prosody();
        prosody["level"] = json!(5.4 - semitones * SEMITONE);
        let pitches = pitches(&prosody);
        assert_near(&[pitches[2] - pitches[0]], &[0.05]);
        assert_near(&[pitches[3] - pitches[0]], &[0.4]);
        (pitches[1] - 5.8) / SEMITONE
    };
    let is = |semitones: f64, expected: f64| (moved(semitones) - expected).abs() < 1e-3;
    assert!(is(0.0, 0.0));
    assert!(is(0.2, 2.0 * 0.1_f64.tanh()));
    assert!(is(4.0, 2.0 * 2.0_f64.tanh()));
    assert!(is(-4.0, -2.0 * 2.0_f64.tanh()));
    assert!(moved(60.0) <= 2.0 + 1e-3);
}

/// Sets each `log_f0` and each pitch of the engine, in the order of the moras.
fn moved(wanted: [Option<f64>; 4], engine: [f64; 4], level: Option<f64>) -> Vec<f64> {
    let (mut prosody, mut answer) = (prosody(), phrases());
    prosody["level"] = json!(level);
    for (at, (wanted, engine)) in wanted.into_iter().zip(engine).enumerate() {
        prosody["phrases"][at / 2]["moras"][at % 2]["log_f0"] = json!(wanted);
        answer[at / 2]["moras"][at % 2]["pitch"] = json!(engine);
    }
    let phrases = applied(&prosody, answer).unwrap();
    let moras = phrases.as_array().unwrap().iter();
    let moras = moras.flat_map(|phrase| phrase["moras"].as_array().unwrap());
    moras.map(|mora| mora["pitch"].as_f64().unwrap()).collect()
}

#[test]
fn a_mora_that_only_the_cloud_has_without_a_voice_moves_with_its_neighbors() {
    let raised = 2.0 * SEMITONE * 2.0_f64.tanh();
    let level = Some(5.0 - 4.0 * SEMITONE);
    // The engine is flat, so any step comes from the mapping.
    let flat = [5.5; 4];
    let whole = [5.5 + raised; 4];
    for wanted in [
        [Some(5.0), None, None, Some(5.0)],
        [None, Some(5.0), Some(5.0), None],
        [Some(5.0), None, None, None],
        [None, None, None, Some(5.0)],
    ] {
        assert_near(&moved(wanted, flat, level), &whole);
    }
    // Between a fall and a rise of 0.3, each one takes a third of the way.
    let between = moved([Some(4.7), None, None, Some(5.3)], flat, None);
    assert_near(&between, &[5.2, 5.4, 5.6, 5.8]);
    // The pitches of the engine keep their own shape on top of it.
    let ends = moved(
        [None, Some(4.9), Some(5.1), None],
        [5.8, 5.5, 5.5, 5.2],
        None,
    );
    assert_near(&ends, &[5.7, 5.4, 5.6, 5.3]);
}

#[test]
fn a_mora_without_a_voice_in_the_engine_stays_without_one() {
    let level = Some(4.0);
    let raised = 5.5 + 2.0 * SEMITONE * (1.0 / (2.0 * SEMITONE)).tanh();
    let wanted = [Some(5.0), None, Some(5.0), None];
    let pitches = moved(wanted, [5.5, 0.0, 0.0, 5.5], level);
    assert_near(&pitches, &[raised, 0.0, 0.0, raised]);
    let engine = [5.9, 0.0, 5.5, 5.8];
    assert_near(&moved([None; 4], engine, level), &engine);
    let wanted = [None, Some(5.0), None, None];
    assert_near(&moved(wanted, engine, level), &engine);
}

#[test]
fn a_moved_mora_stays_in_the_range_of_the_editor() {
    let high = moved(
        [Some(5.0), None, None, Some(5.0)],
        [6.4, 6.49, 0.0, 6.4],
        Some(4.0),
    );
    assert_near(&high, &[6.5, 6.5, 0.0, 6.5]);
}

#[test]
fn a_pitch_stays_in_the_range_of_the_editor() {
    let mut prosody = prosody();
    prosody["phrases"][0]["moras"][0]["log_f0"] = json!(0.0);
    let pitches = pitches(&prosody);
    assert!((3.0..=6.5).contains(&pitches[0]));
    assert!(pitches.iter().all(|pitch| *pitch <= 6.5));
}

#[test]
fn a_locked_phrase_has_the_accent_of_the_engine() {
    let mut prosody = prosody();
    prosody["phrases"][0]["is_locked"] = json!(true);
    let deviation = |values: &[f64]| {
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        let squares = values.iter().map(|value| (value - mean).powi(2));
        (squares.sum::<f64>() / values.len() as f64).sqrt()
    };
    let wide = deviation(&[5.2, 5.4, 5.6]) / deviation(&[5.9, 5.7, 5.5, 5.8]);
    // The phrase still lies around 5.3, which is 5.7 in this voice, but falls now.
    let [first, second] = [5.7 + 0.1 * wide, 5.7 - 0.1 * wide];
    let third = 5.5 + f64::midpoint(second - 5.7, 6.0 - 5.8);
    let expected = [first, second, third, 6.0];
    assert_near(&pitches(&prosody), &expected);

    // Alone in its phrase, the second mora stays at its own height, and the first follows.
    prosody["phrases"][0]["moras"][0]["log_f0"] = Value::Null;
    let pitches = pitches(&prosody);
    assert_near(&[pitches[0] - 5.9], &[pitches[1] - 5.7]);
}

#[test]
fn a_locked_phrase_goes_between_its_neighbors_where_the_engine_has_no_voice() {
    let mut prosody = prosody();
    prosody["phrases"][0]["is_locked"] = json!(true);
    let mut answer = phrases();
    answer[0]["moras"][1]["pitch"] = json!(0.0);
    let phrases = applied(&prosody, answer).unwrap();
    assert_eq!(phrases[0]["moras"][1]["pitch"], 0.0);
    assert!(phrases[0]["moras"][0]["pitch"].as_f64().unwrap() > 0.0);

    let mut flat = self::phrases();
    for (phrase, mora) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        flat[phrase]["moras"][mora]["pitch"] = json!(5.5);
    }
    let phrases = applied(&prosody, flat).unwrap();
    assert_eq!(phrases[0]["moras"][0]["pitch"], 5.3);
}

#[test]
fn another_reading_of_the_engine_is_refused() {
    let mut fewer = phrases();
    fewer[1]["moras"].as_array_mut().unwrap().pop();
    let mut odd = phrases();
    odd[0]["moras"][0]["pitch"] = json!("5");
    let mut long = phrases();
    long[0]["moras"][0]["vowel_length"] = Value::Null;
    for answer in [json!([]), json!({}), json!([1, 2]), fewer, odd, long] {
        assert!(applied(&prosody(), answer).is_none());
    }
    let read = finish(READ, &line(Some(assigned(3)), &prosody()), &own_query());
    let read = line(Some(written(read.unwrap())), &prosody());
    let error = finish(GUIDE, &read, &json!([])).unwrap_err();
    assert!(error.get("en").contains("turn it off"), "{error}");
}

#[test]
fn a_voice_is_made_with_the_prosody() {
    let unread = line(Some(assigned(3)), &prosody());
    let requests = press(unread.clone(), SYNTHESIZE).unwrap();
    let (id, call) = started(&requests).unwrap();
    assert_eq!(
        (id, call.route.path.as_str()),
        (READ_TO_SYNTHESIZE, "/audio_query")
    );

    let requests = finish(id, &unread, &own_query()).unwrap();
    let (id, call) = started(&requests).unwrap();
    assert_eq!(
        (id, call.route.path.as_str()),
        (GUIDE_TO_SYNTHESIZE, "/mora_data")
    );
    assert_eq!(call.query, [("speaker".to_owned(), "3".to_owned())]);
    let id = id.to_owned();

    let read = line(Some(written(requests)), &prosody());
    let requests = finish(&id, &read, &phrases()).unwrap();
    let (id, call) = started(&requests).unwrap();
    assert_eq!((id, call.route.path.as_str()), (SYNTHESIZE, "/synthesis"));
    let query: Value = serde_json::from_str(call.body.as_ref().unwrap()).unwrap();
    assert_eq!(query["speedScale"], 1.0);
    assert_eq!(
        query["accent_phrases"],
        applied(&prosody(), phrases()).unwrap()
    );

    // The reading of the engine is there already, so only the prosody is missing.
    let requests = press(read, SYNTHESIZE).unwrap();
    assert_eq!(started(&requests).unwrap().0, GUIDE_TO_SYNTHESIZE);
}

fn change_prosody(row: &Row, value: &Value) -> Row {
    let mut row = row.clone();
    row.ext.retain(|ext| ext.namespace != PROSODY);
    row.ext.push(Ext {
        namespace: PROSODY.into(),
        auto: false,
        value: value.to_string(),
    });
    row
}

#[test]
fn a_prosody_that_does_not_apply_leaves_the_voice_of_the_engine() {
    let row = guided(&prosody());
    assert_ne!(heard(&row).unwrap(), own_query());
    let mut other_text = prosody();
    other_text["text"] = json!("別の文");
    let mut empty = prosody();
    empty["phrases"] = json!([]);
    for value in [
        json!({ "is_off": true, "prosody": prosody() }),
        json!({ "prosody": other_text }),
        json!({ "prosody": empty }),
        json!({ "style": "happy" }),
        json!({ "prosody": 7 }),
        json!(null),
    ] {
        assert_eq!(heard(&change_prosody(&row, &value)), Some(own_query()));
    }
    let on = json!({ "prosody": prosody() });
    assert_ne!(heard(&change_prosody(&row, &on)), Some(own_query()));
}

#[test]
fn a_new_prosody_makes_the_voice_missing() {
    let artifact = |row: &Row| {
        let view = View {
            surface: Surface::LineRow,
            subject: Subject::Row(row.clone()),
        };
        let nodes = Voicevox::render(view, context(None));
        nodes.into_iter().find_map(|node| match node.kind {
            UiKind::Audio(audio) => Some(audio.artifact),
            _ => None,
        })
    };
    let row = guided(&prosody());
    let before = artifact(&row).unwrap();
    let off = change_prosody(&row, &json!({ "is_off": true, "prosody": prosody() }));
    assert_ne!(artifact(&off).unwrap(), before);

    let mut other = prosody();
    other["id"] = json!("b");
    let changed = change_prosody(&row, &json!({ "prosody": other }));
    assert_ne!(artifact(&changed).unwrap(), before);
    assert_eq!(heard(&changed), None);
    assert!(matches!(
        kind(changed, None, "prosody"),
        Some(UiKind::Text(text)) if text.get("en").contains("not in the voice yet")
    ));
    assert!(matches!(
        kind(row, None, "prosody"),
        Some(UiKind::Text(text)) if text.get("en").starts_with("Speaks with")
    ));
}

#[test]
fn an_edited_pitch_stays_with_its_prosody() {
    let row = guided(&prosody());
    let values = vec![5.0, 5.1, 5.2, 5.3];
    let edited = change(row.clone(), PITCH, SlotValue::Numbers(values)).unwrap();
    let edited = line(Some(written(edited)), &prosody());
    let first = |row: &Row| heard(row).unwrap()["accent_phrases"][0]["moras"][0]["pitch"].clone();
    assert_eq!(first(&edited), 5.0);
    let off = json!({ "is_off": true, "prosody": prosody() });
    assert_eq!(heard(&change_prosody(&edited, &off)), Some(own_query()));

    let again = finish(GUIDE, &edited, &phrases()).unwrap();
    assert_eq!(first(&line(Some(written(again)), &prosody())), 5.0);
    let reset = press(edited.clone(), RESET).unwrap();
    assert_eq!(first(&line(Some(written(reset)), &prosody())), first(&row));

    let mut other = prosody();
    other["id"] = json!("b");
    let again = finish(
        GUIDE,
        &line(Some(edited.ext[0].value.clone()), &other),
        &phrases(),
    );
    assert_eq!(
        first(&line(Some(written(again.unwrap())), &other)),
        first(&row)
    );
}

#[test]
fn a_damaged_reading_does_not_panic() {
    let voice = json!({ "style": 3, "reading": { "text": LINE, "style": 3, "query": 7 } });
    let row = line(Some(voice.to_string()), &prosody());
    assert!(finish(GUIDE, &row, &phrases()).is_err());
}

#[test]
fn the_script_can_ignore_every_prosody() {
    let settings_view = || View {
        surface: Surface::SettingsPage,
        subject: Subject::Script(Script {
            id: "script".into(),
            name: "a".into(),
            total: 1,
            rows: Vec::new(),
            selected: None,
        }),
    };
    let settings = |value: String| Context {
        data: None,
        settings: vec![Ext {
            namespace: NAMESPACE.into(),
            auto: false,
            value,
        }],
    };
    let is_on = |context: Context| {
        let mut nodes = Voicevox::render(settings_view(), context).into_iter();
        nodes.find_map(|node| match node.kind {
            UiKind::Switch(switch) => Some(switch.value),
            _ => None,
        })
    };
    let turn = |is_on: bool, context: Context| {
        let change = SlotChange {
            view: settings_view(),
            slot: USE_PROSODY.into(),
            value: SlotValue::Boolean(is_on),
        };
        written(Voicevox::update(Event::SlotChanged(change), context).unwrap())
    };
    assert_eq!(is_on(context(None)), Some(true));
    let off = turn(false, context(None));
    assert_eq!(is_on(settings(off.clone())), Some(false));

    let row = guided(&prosody());
    let press = Event::Action(Action {
        view: view(row.clone()),
        action: SYNTHESIZE.into(),
    });
    let requests = Voicevox::update(press, settings(off.clone())).unwrap();
    let (id, call) = started(&requests).unwrap();
    assert_eq!(id, SYNTHESIZE);
    let query: Value = serde_json::from_str(call.body.as_ref().unwrap()).unwrap();
    assert_eq!(query, own_query());
    let nodes = Voicevox::render(view(row), settings(off.clone()));
    assert!(format!("{nodes:?}").contains("turned off in the script settings"));

    let on = turn(true, settings(off));
    assert_eq!(is_on(settings(on)), Some(true));
}
