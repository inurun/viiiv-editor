#![allow(
    dead_code,
    unreachable_pub,
    reason = "each test binary uses a different part"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use viiiv_core::{ClientId, Edit, ExtValue, FieldEdit, Kind, Namespace, NewRow, RowId, Time};

pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "viiiv-test-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn copy_of(source: &Path) -> Self {
        let copy = Self::new();
        for entry in fs::read_dir(source).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap();
            if name != "lock" && path.is_file() {
                fs::copy(&path, copy.path().join(name)).unwrap();
            }
        }
        copy
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 32) as usize) % end
    }

    pub fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }

    pub fn pick<T: Clone>(&mut self, items: &[T]) -> Option<T> {
        (!items.is_empty()).then(|| items[self.below(items.len())].clone())
    }
}

pub fn explore(default_seeds: u64, run: impl Fn(u64) + Sync) {
    let seeds: u64 =
        std::env::var("VIIIV_SEEDS").map_or(default_seeds, |seeds| seeds.parse().unwrap());
    let next = AtomicU64::new(0);
    let threads =
        std::thread::available_parallelism().map_or(1, |threads| threads.get().div_ceil(2));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(seed) =
                    Some(next.fetch_add(1, Ordering::Relaxed)).filter(|seed| *seed < seeds)
                {
                    run(seed);
                }
            });
        }
    });
}

pub fn ns(name: &str) -> Namespace {
    Namespace::try_from(name.to_owned()).unwrap()
}

pub fn client(name: &str) -> ClientId {
    name.to_owned().into()
}

pub fn light(value: u64) -> ExtValue {
    ExtValue::parse(value.to_string()).unwrap()
}

pub fn heavy(value: u64) -> ExtValue {
    ExtValue::parse(format!("\"{value}{}\"", "x".repeat(2000))).unwrap()
}

pub fn new_row(text: &str, ext: Vec<(Namespace, ExtValue)>) -> NewRow {
    NewRow {
        kind: Kind::Line,
        text: text.into(),
        time: Time::default(),
        ext,
    }
}

pub fn insert(after: Option<RowId>, text: &str) -> Edit {
    Edit::Insert {
        after,
        rows: vec![new_row(text, Vec::new())],
    }
}

pub fn set_text(id: RowId, text: &str) -> FieldEdit {
    FieldEdit::SetText {
        id,
        text: text.into(),
    }
}

pub fn time(start_ms: u32) -> Time {
    Time::new(Some(start_ms), Some(start_ms + 500)).unwrap()
}

pub fn set_time(id: RowId, time: Time) -> FieldEdit {
    FieldEdit::SetTime { id, time }
}

pub fn set_ext(id: RowId, name: &str, value: ExtValue) -> FieldEdit {
    FieldEdit::SetExt {
        id,
        ns: ns(name),
        value,
    }
}
