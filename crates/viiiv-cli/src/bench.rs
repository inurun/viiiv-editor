use std::path::Path;
use std::time::{Duration, Instant};

use viiiv_core::{
    ClientId, Durability, Edit, Error, ExtValue, FieldEdit, Kind, NewRow, RowId, Script, Time,
};

const CHUNK: usize = 5_000;
const SAMPLES: usize = 200;
const HEAVY_BYTES: usize = 2_000;

pub(crate) fn run(dir: &Path, rows: usize) -> super::Result<()> {
    if rows < CHUNK {
        return Err(format!("bench needs at least {CHUNK} rows").into());
    }
    let reading = super::namespace("reading")?;
    let voice = super::namespace("voice")?;
    let author = super::author();
    let light =
        |value: usize| ExtValue::parse(format!(r#"{{"kana":"ヨミガナ{value}","accent":[1,2,3]}}"#));
    let heavy = |value: usize| ExtValue::parse(format!(r#""{value}{}""#, "x".repeat(HEAVY_BYTES)));

    let mut script = Script::create(dir, Durability::PowerLoss)?;
    let start = Instant::now();
    for chunk in 0..rows.div_ceil(CHUNK) {
        let mut new_rows = Vec::with_capacity(CHUNK);
        for i in chunk * CHUNK..((chunk + 1) * CHUNK).min(rows) {
            new_rows.push(NewRow {
                kind: if i % 100 == 0 {
                    Kind::Section
                } else {
                    Kind::Line
                },
                text: format!("これは{i}行目の台詞です。").into(),
                time: Time::default(),
                ext: vec![(reading.clone(), light(i)?), (voice.clone(), heavy(i)?)],
            });
        }
        script.edit(
            &author,
            vec![Edit::Insert {
                after: script.rows().last(),
                rows: new_rows,
            }],
        )?;
    }
    report("bulk insert", start.elapsed());
    time("flush everything", || script.flush())?;
    drop(script);

    let mut script = time("open", || Script::open(dir, Durability::PowerLoss))?;
    let namespaces = [&reading, &voice];
    time("load namespaces", || {
        namespaces.iter().try_for_each(|ns| script.load(ns))
    })?;

    let id = |sample: usize| RowId((sample * 7919 % rows) as u64 + 1);
    let unedited = |sample: usize| id(sample + SAMPLES);
    commits("commit text", &mut script, &author, |i| {
        Ok(Edit::Field(FieldEdit::SetText {
            id: id(i),
            text: format!("編集 {i}").into(),
        }))
    })?;
    commits("commit insert", &mut script, &author, |i| {
        let row = NewRow {
            kind: Kind::Line,
            text: "追加".into(),
            time: Time::default(),
            ext: Vec::new(),
        };
        Ok(Edit::Insert {
            after: Some(id(i)),
            rows: vec![row],
        })
    })?;
    commits("commit light ext", &mut script, &author, |i| {
        Ok(Edit::Field(FieldEdit::SetExt {
            id: id(i),
            ns: reading.clone(),
            value: light(i)?,
        }))
    })?;
    commits("commit heavy ext", &mut script, &author, |i| {
        Ok(Edit::Field(FieldEdit::SetExt {
            id: id(i),
            ns: voice.clone(),
            value: heavy(i)?,
        }))
    })?;
    commits("commit duplicate", &mut script, &author, |i| {
        Ok(Edit::Duplicate { id: unedited(i) })
    })?;
    commits("commit move", &mut script, &author, |i| {
        Ok(Edit::Move {
            ids: vec![id(i)],
            after: Some(unedited(i)),
        })
    })?;
    commits("commit move of 100 rows", &mut script, &author, |i| {
        let first = i * 100 % (rows - 100);
        Ok(Edit::Move {
            ids: (1..=100).map(|row| RowId((first + row) as u64)).collect(),
            after: (i % 2 == 0).then_some(RowId(rows as u64)),
        })
    })?;
    samples("undo", |_| script.undo(&author).map(drop))?;
    namespaces.iter().for_each(|ns| script.unload(ns));
    commits("commit duplicate (unloaded)", &mut script, &author, |i| {
        Ok(Edit::Duplicate { id: unedited(i) })
    })?;

    samples("search", |i| {
        std::hint::black_box(script.rows().search(&format!("{i}行目")).count());
        Ok(())
    })?;
    samples("read heavy ext", |i| {
        script.ext(unedited(i), &voice).map(drop)
    })?;

    drop(script);
    let mut script = time("open with journal", || {
        Script::open(dir, Durability::PowerLoss)
    })?;
    script.begin_write_back();
    steps("write back", &mut script)?;
    script.edit(
        &author,
        vec![Edit::Field(FieldEdit::SetExt {
            id: id(0),
            ns: reading.clone(),
            value: light(0)?,
        })],
    )?;
    time("flush one ext", || script.flush())?;
    drop(script);

    let mut script = Script::open(dir, Durability::PowerLoss)?;
    let deleted = (0..rows / 10)
        .map(|i| Edit::Delete {
            id: RowId(i as u64 * 10 + 1),
        })
        .collect();
    script.edit(&author, deleted)?;
    script.flush()?;
    drop(script);
    let mut script = Script::open(dir, Durability::PowerLoss)?;
    for ns in namespaces {
        time(&format!("gc plan {}", ns.as_str()), || {
            script.begin_compaction(ns)
        })?;
        steps(&format!("gc {}", ns.as_str()), &mut script)?;
    }
    Ok(())
}

fn commits(
    name: &str,
    script: &mut Script,
    author: &ClientId,
    edit: impl Fn(usize) -> serde_json::Result<Edit>,
) -> super::Result<()> {
    let edits: Vec<Edit> = (0..SAMPLES).map(edit).collect::<serde_json::Result<_>>()?;
    let mut edits = edits.into_iter();
    samples(name, |_| {
        script
            .edit(author, edits.next().into_iter().collect())
            .map(drop)
    })
}

fn samples(name: &str, mut run: impl FnMut(usize) -> Result<(), Error>) -> super::Result<()> {
    let mut times = Vec::with_capacity(SAMPLES);
    for i in 0..SAMPLES {
        let start = Instant::now();
        run(i)?;
        times.push(start.elapsed());
    }
    distribution(name, times);
    Ok(())
}

fn steps(name: &str, script: &mut Script) -> super::Result<()> {
    let mut times = Vec::new();
    loop {
        let start = Instant::now();
        let is_running = script.step()?;
        times.push(start.elapsed());
        if !is_running {
            break;
        }
    }
    report(
        &format!("{name}: {} steps", times.len()),
        times.iter().sum(),
    );
    distribution(&format!("{name}: per step"), times);
    Ok(())
}

fn time<T>(name: &str, run: impl FnOnce() -> Result<T, Error>) -> super::Result<T> {
    let start = Instant::now();
    let value = run()?;
    report(name, start.elapsed());
    Ok(value)
}

fn report(name: &str, time: Duration) {
    println!("{name:<32} {:>9.3} ms", milliseconds(time));
}

fn distribution(name: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let at = |percent: usize| milliseconds(times[(times.len() - 1) * percent / 100]);
    println!(
        "{name:<32} p50 {:>9.3} ms   p99 {:>9.3} ms   max {:>9.3} ms",
        at(50),
        at(99),
        at(100)
    );
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}
