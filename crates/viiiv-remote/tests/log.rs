use std::fs;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use tracing_subscriber::fmt::MakeWriter;
use viiiv_host::Desk;
use viiiv_remote::Remote;

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Log {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}

#[test]
fn neither_keys_nor_pairing_codes_nor_the_relay_are_logged() {
    let log = Log::default();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(log.clone());
    // The connection has its own thread, so only the subscriber of the whole process hears it.
    tracing::subscriber::set_global_default(subscriber.finish()).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let remote = Remote::start(desk, dir.path()).unwrap();
    remote
        .set_relay(Some("ws://127.0.0.1:1".to_owned()))
        .unwrap();
    remote.offer().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !log.text().contains(r#""state":"failed""#) {
        assert!(Instant::now() < deadline, "{}", log.text());
        std::thread::sleep(Duration::from_millis(5));
    }

    let code = remote.view().offer.unwrap().code;
    let settings = fs::read(dir.path().join("remote.json")).unwrap();
    let settings: Value = serde_json::from_slice(&settings).unwrap();
    let log = log.text();
    assert!(log.contains("relay changed"));
    for private in [
        code.as_str(),
        code.strip_prefix("viiiv1:").unwrap(),
        settings["keys"]["private"].as_str().unwrap(),
        settings["room_secret"].as_str().unwrap(),
        "127.0.0.1:1",
    ] {
        assert!(!log.contains(private), "{private}");
    }
}
