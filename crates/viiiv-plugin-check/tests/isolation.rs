mod common;

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use common::*;
use viiiv_core::{Body, ClientMessage, Edit, FieldEdit, Host, Request};
use viiiv_plugin_host::{Grant, Tier};

const ROUNDS: u64 = 50;
const HEALTHY: usize = 18;
const BUDGET: Duration = Duration::from_millis(100);

fn p99(mut times: Vec<Duration>) -> Duration {
    times.sort_unstable();
    times[times.len() * 99 / 100]
}

#[test]
fn an_unresponsive_plugin_delays_neither_the_host_nor_the_others() {
    let f = Fixture::new();
    let speaker = f
        .runtime
        .inspect(&f.shipped("plain_speaker"), Tier::BuiltIn);
    let speaker = speaker.unwrap();
    let hostile = ["loop", "trap"].map(|flaw| {
        let installed = f.runtime.inspect(&f.hostile(flaw), Tier::ThirdParty);
        installed.unwrap()
    });
    let approved = BTreeSet::new();

    let start = Instant::now();
    let load = |_| f.load_approved(&speaker, &approved);
    let healthy: Vec<_> = (0..HEALTHY).map(load).collect();
    let unhealthy = hostile.each_ref().map(|p| f.load_approved(p, &approved));
    let answers = healthy.iter().map(|p| p.render(&f.script, FIRST).unwrap());
    for answer in answers.collect::<Vec<_>>() {
        answer.recv().unwrap().unwrap();
    }
    let loaded = start.elapsed();
    drop(unhealthy);

    let dir = f.dir.path().to_owned();
    let mut host = Host::new(f.script);
    let connection = host.connect(author(), BTreeSet::new());
    let mut edits = Vec::new();
    let mut renders = Vec::new();
    for seq in 1..=ROUNDS {
        // A failed plugin answers at once, so it is loaded again to misbehave in every round.
        let unhealthy = hostile.each_ref().map(|installed| {
            let folders = viiiv_plugin_host::Folders {
                project: dir.clone(),
                plugin_data: dir.clone(),
                work: dir.clone(),
            };
            f.runtime
                .load(installed, Grant::default(), folders, "script".into())
                .unwrap()
        });
        let failures = unhealthy
            .each_ref()
            .map(|plugin| plugin.render(host.script(), FIRST).unwrap());

        let start = Instant::now();
        let text = FieldEdit::SetText {
            id: FIRST,
            text: seq.to_string().into(),
        };
        let request = Request {
            seq,
            settled: seq - 1,
            base: host.script().ver(),
            body: Body::Edit(vec![Edit::Field(text)]),
        };
        host.receive(&connection, ClientMessage::Request(request))
            .unwrap();
        let answers = healthy.iter().map(|p| p.render(host.script(), FIRST));
        let answers: Vec<_> = answers.map(Result::unwrap).collect();
        edits.push(start.elapsed());
        for answer in answers {
            answer.recv().unwrap().unwrap();
            renders.push(start.elapsed());
        }
        for failure in failures {
            assert!(failure.recv().unwrap().is_err());
        }
    }
    let (edit, render) = (p99(edits), p99(renders));
    println!("20 plugins loaded in {loaded:?}, p99 of edits {edit:?} and of renders {render:?}");
    assert!(edit < BUDGET && render < BUDGET, "{edit:?} {render:?}");
}
