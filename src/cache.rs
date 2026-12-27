// What Rosetta keeps between runs, outside the repo and the results: the programs it picked, so
// only the first run after a change has to pick them, and the answers a bench run has had so far,
// so one that was stopped can go on (bench --resume). Private programs go through both, so the
// files are readable only by whoever ran it.

use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::decompiler::{Decompiler, External};

// ROSETTA_CACHE, or rosetta/ in the user's cache directory. None when there's nowhere to write:
// everything works without it, only slower
fn dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = var("ROSETTA_CACHE")
        .or_else(|| var("XDG_CACHE_HOME").map(|d| d.join("rosetta")))
        .or_else(|| var("LOCALAPPDATA").map(|d| d.join("rosetta")))
        .or_else(|| var("HOME").map(|d| d.join(".cache/rosetta")))?;
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn private_file(path: &Path, append: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).write(true).append(append).truncate(!append);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

// Hashes parts so that no two lists of them run together
pub fn digest<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> String {
    let mut h = Sha256::new();
    for part in parts {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part);
    }
    h.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect()
}

// What make returns, from the last time it was made with this key. The key holds this binary too:
// anything that decides what gets picked is either in there or in the parts the caller gives
pub fn picked<T: Serialize + DeserializeOwned>(what: &str, parts: &[&[u8]], make: impl FnOnce() -> T) -> T {
    let exe = std::env::current_exe().and_then(fs::read).ok();
    let (Some(dir), Some(exe)) = (dir(), exe) else { return make() };
    let key = digest([what.as_bytes(), &exe].into_iter().chain(parts.iter().copied()));
    let path = dir.join(format!("picks-{key}.json"));
    if let Some(kept) = fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return kept;
    }
    let made = make();
    // written beside it and renamed, so another run never reads half of it
    let partial = dir.join(format!("picks-{key}.{}.tmp", std::process::id()));
    let written = private_file(&partial, false).and_then(|mut f| f.write_all(&serde_json::to_vec(&made)?));
    if written.and_then(|()| fs::rename(&partial, &path)).is_err() {
        let _ = fs::remove_file(&partial);
    }
    forget_old(&dir);
    made
}

// every build picks under a key of its own, so what hasn't been written for a month goes
fn forget_old(dir: &Path) {
    let month = Duration::from_secs(30 * 24 * 3600);
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| SystemTime::now().duration_since(t).is_ok_and(|age| age > month));
        if old && (name.starts_with("picks-") || name.starts_with("run-")) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Header {
    run: String,
}

#[derive(Serialize, Deserialize)]
struct Answer {
    // which bytecode, and which time it was asked about in this run (a pass can be decompiled twice)
    key: String,
    nth: u32,
    source: String,
    cpu_us: u64,
}

// A decompiler whose answers are written down as they come. Only sources are: a refusal, a crash
// or a timeout is asked again on a resumed run, since stopping a run can be what caused it
pub struct Journal<'a> {
    inner: &'a External,
    known: HashMap<(String, u32), (String, Duration)>,
    asked: Mutex<HashMap<String, u32>>,
    file: Option<Mutex<File>>,
    path: PathBuf,
    reused: AtomicUsize,
}

impl<'a> Journal<'a> {
    // place: which run this is, the same when it's started again. run: everything its answers
    // depend on, so a decompiler that was rebuilt meanwhile isn't graded on its old answers
    pub fn open(inner: &'a External, place: &[&[u8]], run: &[&[u8]], resume: bool) -> Result<Journal<'a>, String> {
        let run = digest(run.iter().copied().chain([inner.stamp().as_bytes()]));
        let mut journal = Journal { inner, known: HashMap::new(), asked: Mutex::default(), file: None, path: PathBuf::new(), reused: AtomicUsize::new(0) };
        let Some(dir) = dir() else { return Ok(journal) };
        journal.path = dir.join(format!("run-{}.jsonl", digest(place.iter().copied())));
        let text = if resume { fs::read(&journal.path).ok() } else { None };
        let mut going_on = false;
        if let Some(text) = &text {
            let mut lines = text.split(|&b| b == b'\n');
            let header = lines.next().and_then(|l| serde_json::from_slice::<Header>(l).ok());
            if header.is_some_and(|h| h.run == run) {
                going_on = true;
                // (a line cut short by the stop doesn't parse, and is asked again)
                for a in lines.filter_map(|l| serde_json::from_slice::<Answer>(l).ok()) {
                    journal.known.insert((a.key, a.nth), (a.source, Duration::from_micros(a.cpu_us)));
                }
            } else {
                return Err(format!("{}: the decompiler, its version or the suite changed since that run was stopped. Run it without --resume to start over", inner.name()));
            }
        }
        if let Ok(mut file) = private_file(&journal.path, going_on) {
            let start = if going_on { "\n".to_string() } else { serde_json::to_string(&Header { run }).unwrap() + "\n" };
            if file.write_all(start.as_bytes()).is_ok() {
                journal.file = Some(Mutex::new(file));
            }
        }
        Ok(journal)
    }

    pub fn known(&self) -> usize {
        self.known.len()
    }

    pub fn reused(&self) -> usize {
        self.reused.load(Ordering::Relaxed)
    }

    // the result is written: nothing left to resume
    pub fn finish(self) {
        if self.file.is_some() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Decompiler for Journal<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn decompile(&self, bytecode: &[u8]) -> (Result<String, String>, Duration) {
        let key = digest([bytecode]);
        let nth = {
            let mut asked = self.asked.lock().unwrap();
            let n = asked.entry(key.clone()).or_default();
            *n += 1;
            *n
        };
        let at = (key, nth);
        if let Some((source, cpu)) = self.known.get(&at) {
            self.reused.fetch_add(1, Ordering::Relaxed);
            return (Ok(source.clone()), *cpu);
        }
        let (answer, cpu) = self.inner.decompile(bytecode);
        if let (Ok(source), Some(file)) = (&answer, &self.file) {
            let line = serde_json::to_string(&Answer { key: at.0, nth, source: source.clone(), cpu_us: cpu.as_micros() as u64 }).unwrap() + "\n";
            let _ = file.lock().unwrap().write_all(line.as_bytes());
        }
        (answer, cpu)
    }
}
