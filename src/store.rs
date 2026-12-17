//! What a pair keeps on disk, in `~/.local/state/pair/<id>/`:
//!
//! - `meta.json`    who is in it and the message count; change it only in `update`
//! - `log.jsonl`    the conversation
//! - `inbox-N`      lines for member N, unless messages are pushed to it;
//!   `cursor-N` is how many bytes it has read
//! - `heartbeat-N`  touched while member N runs `pair listen`
//!
//! Member 1 started the pair, member 2 joined it.

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions, TryLockError};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::Result;

#[derive(Serialize, Deserialize, Clone)]
pub struct Member {
    pub agent: String,
    pub name: String,
    pub session: String,
    pub terminal: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Meta {
    pub id: String,
    pub created: f64,
    pub cwd: String,
    pub task: String,
    pub members: Vec<Member>,
    /// The Rex pane opened for member 2.
    #[serde(default)]
    pub pane: Option<String>,
    /// The starter is waiting to hear that someone joined.
    #[serde(default)]
    pub awaited: bool,
    pub sent: i64,
    pub limit: i64,
    pub ended: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum Entry {
    Event { event: String },
    Message { n: i64, t: String, from: String, text: String },
}

pub struct Pair {
    pub id: String,
    pub dir: PathBuf,
}

pub fn at<T>(path: &Path, r: std::io::Result<T>) -> Result<T> {
    r.map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse<'a, T: Deserialize<'a>>(path: &Path, data: &'a [u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(|e| format!("{}: {e}", path.display()))
}

/// Not from $TMPDIR: whoever runs a command can set that to anything.
pub fn temp_folders() -> Vec<PathBuf> {
    [Some(PathBuf::from("/tmp")), own_temp_folder()]
        .into_iter()
        .flatten()
        .filter_map(|d| fs::canonicalize(d).ok())
        .collect()
}

/// macOS gives each user one.
#[cfg(target_os = "macos")]
fn own_temp_folder() -> Option<PathBuf> {
    let mut buf = [0u8; 1024];
    // SAFETY: confstr writes at most `len` bytes, ending in a zero, to `buf`.
    let n = unsafe {
        libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, buf.as_mut_ptr().cast(), buf.len())
    };
    (1..=buf.len()).contains(&n).then(|| String::from_utf8_lossy(&buf[..n - 1]).into_owned().into())
}

#[cfg(not(target_os = "macos"))]
fn own_temp_folder() -> Option<PathBuf> {
    None
}

pub fn root() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(Path::new(&home).join(".local/state/pair"))
}

/// An exclusive lock, held until the returned file is dropped.
fn lock(path: &Path) -> Result<File> {
    let f = at(path, File::create(path))?;
    at(path, f.lock())?;
    Ok(f)
}

/// The state folder, made if this is the first time.
pub fn make_root() -> Result<PathBuf> {
    let root = root()?;
    at(&root, fs::create_dir_all(&root))?;
    at(&root, fs::set_permissions(&root, Permissions::from_mode(0o700)))?;
    Ok(root)
}

/// Held for the life of the process: one start or join at a time.
pub fn registry_lock() -> Result<File> {
    lock(&make_root()?.join("lock"))
}

/// Pairs that have not ended.
pub fn open_pairs() -> Result<Vec<(Pair, Meta)>> {
    let root = root()?;
    let entries = match fs::read_dir(&root) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        r => at(&root, r)?,
    };
    let mut pairs = vec![];
    for e in entries {
        let dir = at(&root, e)?.path();
        let path = dir.join("meta.json");
        if !path.is_file() {
            continue;
        }
        // Pairs from before 0.3 have another shape. Only `pair log` opens those.
        if let Ok(m) = parse::<Meta>(&path, &at(&path, fs::read(&path))?)
            && !m.ended
        {
            pairs.push((Pair { id: m.id.clone(), dir }, m));
        }
    }
    Ok(pairs)
}

pub fn new_id() -> Result<String> {
    let mut b = [0u8; 3];
    let path = Path::new("/dev/urandom");
    at(path, File::open(path).and_then(|mut f| f.read_exact(&mut b)))?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

/// Local wall-clock time, HH:MM:SS.
pub fn clock() -> String {
    let secs = now() as _;
    // SAFETY: both pointers are to live locals, and all-zero is a valid `tm`.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

impl Pair {
    pub fn open(id: &str) -> Result<Pair> {
        // Also keeps an ID from naming a path outside the state folder.
        if id.is_empty() || !id.chars().all(char::is_alphanumeric) {
            return Err("bad pair id".into());
        }
        let dir = root()?.join(id);
        if !dir.join("meta.json").exists() {
            return Err(format!("no pair {id}"));
        }
        Ok(Pair { id: id.into(), dir })
    }

    /// Call with the registry lock held, which also makes the root folder.
    pub fn create(meta: &Meta) -> Result<Pair> {
        let p = Pair { dir: root()?.join(&meta.id), id: meta.id.clone() };
        at(&p.dir, DirBuilder::new().mode(0o700).create(&p.dir))?;
        p.write_meta(meta)?;
        Ok(p)
    }

    pub fn meta(&self) -> Result<Meta> {
        let path = self.dir.join("meta.json");
        parse(&path, &at(&path, fs::read(&path))?)
    }

    fn write_meta(&self, m: &Meta) -> Result {
        let (tmp, path) = (self.dir.join("meta.tmp"), self.dir.join("meta.json"));
        let json = serde_json::to_vec_pretty(m).map_err(|e| e.to_string())?;
        at(&tmp, fs::write(&tmp, json))?;
        at(&path, fs::rename(&tmp, &path))
    }

    /// Change the meta under the pair's lock. Nothing is saved if `f` fails.
    pub fn update<T>(&self, f: impl FnOnce(&mut Meta) -> Result<T>) -> Result<T> {
        let _lock = lock(&self.dir.join("lock"))?;
        let mut m = self.meta()?;
        let out = f(&mut m)?;
        self.write_meta(&m)?;
        Ok(out)
    }

    fn append(&self, file: &str, entry: &Entry) -> Result {
        let path = self.dir.join(file);
        let mut line = serde_json::to_string(entry).map_err(|e| e.to_string())?;
        line.push('\n');
        let f = OpenOptions::new().append(true).create(true).open(&path);
        at(&path, f.and_then(|mut f| f.write_all(line.as_bytes())))
    }

    pub fn log(&self, entry: &Entry) -> Result {
        self.append("log.jsonl", entry)
    }

    pub fn messages(&self) -> Result<Vec<Entry>> {
        let path = self.dir.join("log.jsonl");
        lines(&path, &read_or_empty(&path)?)
    }

    pub fn inbox(&self, member: usize, entry: &Entry) -> Result {
        self.append(&format!("inbox-{member}"), entry)
    }

    /// New inbox entries, and the position to `mark_read` once they are shown.
    /// A line still being written is left for next time.
    pub fn unread(&self, member: usize) -> Result<(Vec<Entry>, Option<usize>)> {
        let inbox = self.dir.join(format!("inbox-{member}"));
        let cursor = self.dir.join(format!("cursor-{member}"));
        let pos = match read_or_empty(&cursor)? {
            c if c.is_empty() => 0,
            c => String::from_utf8_lossy(&c)
                .trim()
                .parse()
                .map_err(|e| format!("{}: {e}", cursor.display()))?,
        };
        let data = read_or_empty(&inbox)?;
        let new = data.get(pos..).unwrap_or_default();
        match new.iter().rposition(|b| *b == b'\n') {
            Some(last) => Ok((lines(&inbox, &new[..=last])?, Some(pos + last + 1))),
            None => Ok((vec![], None)),
        }
    }

    pub fn mark_read(&self, member: usize, pos: usize) -> Result {
        let path = self.dir.join(format!("cursor-{member}"));
        at(&path, fs::write(&path, pos.to_string()))
    }

    pub fn listen_lock(&self, member: usize) -> Result<File> {
        let path = self.dir.join(format!("listen-{member}.lock"));
        let f = at(&path, File::create(&path))?;
        match f.try_lock() {
            Ok(()) => Ok(f),
            Err(TryLockError::WouldBlock) => Err("already listening to this pair".into()),
            Err(TryLockError::Error(e)) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn beat(&self, member: usize) -> Result {
        let path = self.dir.join(format!("heartbeat-{member}"));
        at(&path, File::create(&path).and_then(|f| f.set_modified(SystemTime::now())))
    }

    pub fn stop_beat(&self, member: usize) {
        let _ = fs::remove_file(self.dir.join(format!("heartbeat-{member}")));
    }

    pub fn listening(&self, member: usize) -> bool {
        fs::metadata(self.dir.join(format!("heartbeat-{member}")))
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(5))
    }
}

fn read_or_empty(path: &Path) -> Result<Vec<u8>> {
    match fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(vec![]),
        r => at(path, r),
    }
}

fn lines(path: &Path, data: &[u8]) -> Result<Vec<Entry>> {
    data.split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(|l| parse(path, l)).collect()
}
