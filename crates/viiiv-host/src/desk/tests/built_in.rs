use viiiv_core::Time;

use super::*;

fn view(surface: Surface) -> View {
    View { surface, row: None }
}

impl Client {
    /// Another client of the same script, for another plugin.
    fn using(&self, plugin: &str) -> Self {
        let mut client = Self::at(&self.desk, self.seat.key());
        client.plugin = plugin.to_owned().try_into().unwrap();
        client
    }

    /// A client of a new script in the same project.
    fn beside(&self, script: &str) -> Self {
        let ScriptKey { project, script } = key(script);
        Self::at(
            &self.desk,
            &self.desk.create_script(project, script).unwrap(),
        )
    }

    /// A client of the script with the same name in a new project, for the same plugin.
    fn elsewhere(&self) -> Self {
        let elsewhere = ScriptKey {
            project: self.desk.create_project("another").unwrap(),
            script: self.seat.key().script.clone(),
        };
        Self::at(&self.desk, &elsewhere).using(self.plugin.as_str())
    }

    fn append(&self, text: &str) -> RowId {
        let after = self.lines().last().map(|(id, ..)| *id);
        let insert = |session: &mut Session| session.insert(&author(), after, Kind::Line, text);
        self.seat.with(insert).unwrap().unwrap()
    }

    fn lines(&self) -> Vec<(RowId, String, Time)> {
        let read = |session: &mut Session| {
            let rows = session.script().rows().iter();
            rows.map(|row| (row.id, row.text.to_string(), row.time))
                .collect()
        };
        self.seat.with(read).unwrap()
    }

    fn texts(&self, view: View) -> String {
        let panel = self.panel(view);
        let nodes = panel["tree"].as_array().unwrap().iter();
        let texts = nodes.filter_map(|node| node["text"].as_str());
        texts.collect::<Vec<_>>().join("\n")
    }
}

fn text(text: &str) -> SlotValue {
    SlotValue::Text(text.to_owned())
}

fn time(start: u32, end: u32) -> Time {
    Time::new(Some(start), Some(end)).unwrap()
}

#[test]
fn a_time_from_the_timeline_is_committed_and_undone() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path()).using("viiiv.timeline");
    let row = client.append("明日");
    let timeline = view(Surface::BottomPanel);
    client
        .set(timeline, &format!("end:{}", row.0), text("0:02.5"))
        .unwrap();
    client
        .set(timeline, "position", SlotValue::Number(1_000.0))
        .unwrap();
    client
        .press(timeline, &format!("start-here:{}", row.0))
        .unwrap();
    assert_eq!(client.lines()[0].2, time(1_000, 2_500));
    assert!(client.texts(timeline).contains("▶ 明日"));

    let late = client.set(timeline, &format!("start:{}", row.0), text("0:03"));
    assert!(late.is_err(), "the end comes first");
    let undo = |session: &mut Session| session.undo(&author());
    client.seat.with(undo).unwrap().unwrap();
    assert_eq!(
        client.lines()[0].2,
        Time::new(None, Some(2_500)).unwrap(),
        "the position is not part of the script"
    );
    let gone = View {
        row: Some(RowId(row.0 + 1)),
        ..timeline
    };
    assert!(client.seat.panel(gone).unwrap().is_none());
    client.quit();

    let client = Client::start(dir.path()).using("viiiv.timeline");
    assert!(client.texts(timeline).contains("0:01.000"));
}

#[test]
fn a_template_carries_the_settings_of_a_script_to_another() {
    let dir = tempfile::tempdir().unwrap();
    let first = Client::start(dir.path());
    let speakers = first.using("viiiv.plain-speaker");
    let cast = view(Surface::SpeakerPicker);
    let before = speakers.panel(cast)["tree"].clone();
    speakers.press(cast, "add").unwrap();
    let after = speakers.panel(cast)["tree"].clone();
    assert_ne!(after, before);

    let templates = first.using("viiiv.templates");
    let settings = view(Surface::SettingsPage);
    let refused = templates.set(settings, "save", text("対談"));
    assert!(refused.is_err(), "not approved");
    templates.approve();
    templates.set(settings, "save", text("対談")).unwrap();

    let second = first.beside("second");
    let speakers = second.using("viiiv.plain-speaker");
    assert_eq!(speakers.panel(cast)["tree"], before);
    let templates = second.using("viiiv.templates");
    templates.press(settings, "apply:対談").unwrap();
    assert_eq!(speakers.panel(cast)["tree"], after);

    templates
        .press(view(Surface::PluginPage), "remove:対談")
        .unwrap();
    templates.press(settings, "apply:対談").unwrap();
    templates
        .press(view(Surface::PluginPage), "confirm:対談")
        .unwrap();
    assert!(templates.press(settings, "apply:対談").is_err());
    assert_eq!(speakers.panel(cast)["tree"], after, "it was a copy");
}

#[test]
fn scripts_of_the_same_name_in_two_projects_share_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let first = Client::start(dir.path()).using("viiiv.subtitle");
    let second = first.elsewhere();
    let target = view(Surface::ExportTarget);
    let before = second.panel(target)["tree"].clone();
    let paste = |text_of_cue: &str| {
        let cue = format!("1\n00:00:01,000 --> 00:00:02,000\n{text_of_cue}\n");
        first.set(target, "paste", text(&cue)).unwrap();
    };

    paste("秘密");
    let draft = first.panel(target)["tree"].clone();
    assert_ne!(draft, before);
    assert_eq!(second.panel(target)["tree"], before);
    assert!(second.press(target, "import").is_err());
    assert!(second.lines().is_empty());
    let _ = second.press(target, "discard");
    assert_eq!(first.panel(target)["tree"], draft);

    first.press(target, "import").unwrap();
    first.press(target, "export").unwrap();
    first.settle(target);
    assert!(first.texts(target).contains("default.srt"));
    assert_eq!(second.panel(target)["tree"], before);

    let [first, second] = [&first, &second].map(|client| client.using("viiiv.timeline"));
    let timeline = view(Surface::BottomPanel);
    let position = SlotValue::Number(1_500.0);
    first.set(timeline, "position", position).unwrap();
    assert!(first.texts(timeline).contains("0:01.500"));
    assert!(!second.texts(timeline).contains("0:01.500"));
    let position = SlotValue::Number(2_500.0);
    second.set(timeline, "position", position).unwrap();
    assert!(first.texts(timeline).contains("0:01.500"));
    assert!(second.texts(timeline).contains("0:02.500"));
}

#[test]
fn a_file_full_of_open_marks_is_read_in_time() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path()).using("viiiv.subtitle");
    let target = view(Surface::ExportTarget);
    let marks = "<".repeat(60_000);
    let cue = format!("1\n00:00:01,000 --> 00:00:02,000\n{marks}>\n");
    client.set(target, "paste", text(&cue)).unwrap();
    client.press(target, "import").unwrap();
    assert_eq!(client.lines()[0].1.len(), marks.len() + 1);
}

#[test]
fn a_subtitle_is_the_same_after_an_export_and_an_import() {
    let dir = tempfile::tempdir().unwrap();
    let first = Client::start(dir.path()).using("viiiv.subtitle");
    let target = view(Surface::ExportTarget);
    first.press(target, "export").unwrap();
    first.settle(target);
    assert_ne!(
        first.panel(target)["error"],
        Value::Null,
        "nothing to write"
    );

    // More lines than a plugin gets at once.
    let count = 1_200;
    let cues = (0..count).map(|at| {
        format!(
            "{at}\n00:{:02}:{:02},000 --> 01:00:00,500\n行{at}\n\n",
            at / 60,
            at % 60
        )
    });
    first
        .set(target, "paste", text(&cues.collect::<String>()))
        .unwrap();
    assert!(first.lines().is_empty(), "not confirmed yet");
    first.press(target, "import").unwrap();
    let lines = first.lines();
    assert_eq!(lines.len(), count);
    assert_eq!(lines[61].1, "行61");
    assert_eq!(lines[61].2, time(61_000, 3_600_500));

    let exports = dir.path().join("projects/default/exports");
    for (format, file) in [("srt", "default.srt"), ("vtt", "default.vtt")] {
        first
            .set(target, "format", SlotValue::Texts(vec![format.into()]))
            .unwrap();
        first.press(target, "export").unwrap();
        first.settle(target);
        assert!(
            first.texts(target).contains(file),
            "{}",
            first.panel(target)
        );
        let written = fs::read_to_string(exports.join(file)).unwrap();

        let second = first.beside(format).using("viiiv.subtitle");
        second.set(target, "paste", text(&written)).unwrap();
        second.press(target, "import").unwrap();
        let read: Vec<_> = second.lines().into_iter().map(|(_, a, b)| (a, b)).collect();
        let lines: Vec<_> = lines.iter().map(|(_, a, b)| (a.clone(), *b)).collect();
        assert_eq!(read, lines);
    }

    let undo = |session: &mut Session| session.undo(&author());
    first.seat.with(undo).unwrap().unwrap();
    first.seat.with(undo).unwrap().unwrap();
    first.seat.with(undo).unwrap().unwrap();
    assert!(first.lines().is_empty(), "the import is one step");
}

#[test]
fn a_line_is_read_in_the_voice_of_its_speaker() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (voicevox, row) = Client::ready(dir.path(), &engine);
    let picker = view(Surface::SpeakerPicker);
    voicevox.press(picker, "speakers").unwrap();
    voicevox.settle(picker);
    let voice = voicevox.node(picker, "text");
    assert_eq!(
        (&voice["id"], &voice["text"]),
        (&json!("voice:3"), &json!("ずんだもん"))
    );

    let speakers = voicevox.using("viiiv.plain-speaker");
    let added = r#"{"id":"z","name":"ずんだもん","voices":{"viiiv.voicevox":"3"}}"#;
    let added = SlotValue::Texts(vec![added.to_owned()]);
    speakers.set(picker, "add", added).unwrap();
    let chosen = SlotValue::Texts(vec!["z".to_owned()]);
    speakers.set(row, "speaker", chosen).unwrap();
    voicevox.press(row, "read").unwrap();
    voicevox.settle(row);
    voicevox.press(row, "synthesize").unwrap();
    voicevox.settle(row);
    assert!(!voicevox.sound(row).is_empty());

    let kept = voicevox.seat.speaker_namespaces().unwrap();
    let kept: Vec<_> = kept.iter().map(|ns| ns.as_str()).collect();
    assert_eq!(kept, ["speaker"], "a new line takes over no reading");
}

#[test]
fn voices_become_one_file_at_their_times() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (voicevox, first) = Client::ready(dir.path(), &engine);
    voicevox.press(first, "speakers").unwrap();
    voicevox.settle(first);
    let second = voicevox.append("今日");
    for row in [first, second] {
        voicevox.choose_style(row, "3");
        voicevox.settle(row);
    }
    // Otherwise the two would share one sound.
    let pitch = SlotValue::Numbers(vec![6.0, 3.0]);
    voicevox.set(second, "pitch", pitch).unwrap();
    voicevox.press(first, "synthesize").unwrap();
    voicevox.settle(first);

    let export = voicevox.using("viiiv.audio-export");
    let target = view(Surface::ExportTarget);
    let file = dir.path().join("projects/default/exports/default.wav");
    let fails = |part: &str| {
        // Refused at once, or shown after the job.
        let error = export.press(target, "export").err().unwrap_or_else(|| {
            export.settle(target);
            export.panel(target).to_string()
        });
        assert!(error.contains(part), "{error}");
        assert!(!file.exists());
    };
    fails("approve");
    export.approve();
    fails("今日");

    voicevox.press(second, "synthesize").unwrap();
    voicevox.settle(second);
    let timeline = voicevox.using("viiiv.timeline");
    let start = format!("start:{}", second.0);
    timeline
        .set(view(Surface::BottomPanel), &start, text("0:10"))
        .unwrap();
    export.press(target, "export").unwrap();
    export.settle(target);
    assert!(
        export.texts(target).contains("2 lines"),
        "{}",
        export.panel(target)
    );

    let elsewhere = export.elsewhere();
    assert!(!elsewhere.texts(target).contains("2 lines"));

    let sound = |row| voicevox.sound(row).split_off(WAV_HEAD_BYTES);
    let (one, other) = (sound(first), sound(second));
    let mut expected = one;
    expected.resize(20_000, 0);
    expected.extend(other);
    assert!(fs::read(&file).unwrap() == wav(&expected));

    let artifacts = dir.path().join("projects/default/artifacts");
    fs::remove_dir_all(artifacts).unwrap();
    fs::remove_file(&file).unwrap();
    fails("明日");
}

#[test]
fn a_shortcut_does_what_the_button_does_until_the_plugin_may_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path()).using("viiiv.timeline");
    let row = client.insert("one");
    let shortcuts = || {
        let views = client.desk.shortcuts(|_| true).unwrap();
        let views = serde_json::to_value(views).unwrap();
        let mut views = views.as_array().unwrap().iter();
        let view = views.find(|view| view["id"] == client.plugin.as_str());
        view.map(|view| view["shortcuts"].clone())
    };
    let view = View {
        surface: Surface::BottomPanel,
        row: Some(row),
    };
    client
        .set(view, "position", SlotValue::Number(1_500.0))
        .unwrap();
    let start = shortcuts().unwrap()[0]["action"].clone();
    client.press(view, start.as_str().unwrap()).unwrap();
    let time = client.seat.with(|session| session.row(row).unwrap().time);
    assert_eq!(time.unwrap().start_ms(), Some(1_500));

    client.set_enabled(false);
    assert_eq!(shortcuts(), None);
    assert!(client.press(view, start.as_str().unwrap()).is_err());
}

#[test]
fn shortcuts_of_a_plugin_that_waits_for_approval_are_not_offered() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path()).using("viiiv.audio-export");
    let has_any = || {
        let views = client.desk.shortcuts(|_| true).unwrap();
        let views = serde_json::to_value(views).unwrap();
        let mut views = views.as_array().unwrap().iter();
        views.any(|view| view["id"] == client.plugin.as_str())
    };
    assert!(!has_any());
    client.approve();
    assert!(has_any());
}
