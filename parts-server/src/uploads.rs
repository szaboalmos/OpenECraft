//! EDZ archives uploaded through the web page (`POST /api/v1/uploads`): written to a
//! folder beside the database while they arrive, then imported one after the other by the
//! command line (`openecraft-cli parts_import`) against this server with the token of the
//! user who uploaded them. An archive of several gigabytes so goes the way of every import
//! (merged with the known parts, its files attached, its data tidied, the EPLAN master
//! data of the server), and a crash of the import does not stop the server. The jobs are
//! kept until the server stops.

use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

/// Largest upload by default, in gigabytes.
pub const DEFAULT_MAX_GB: u64 = 10;

/// Jobs the list keeps: the newest.
const KEPT_JOBS: usize = 50;

/// How uploads are stored and imported.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Folder of the uploaded files until they are imported.
    pub dir: PathBuf,
    /// The command line program that imports them.
    pub importer: PathBuf,
    /// Largest upload in bytes.
    pub max_bytes: u64,
    /// Address the importer reaches this server at.
    pub server: String,
}

/// Where an upload is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Uploading,
    Waiting,
    Running,
    Done,
    Failed,
}

/// An uploaded file and its import.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Job {
    pub id: u64,
    /// File name as uploaded.
    pub name: String,
    /// Who uploaded it.
    pub user: String,
    /// Bytes received.
    pub bytes: u64,
    pub state: JobState,
    /// Parts files imported of all ([`progress`]); 0 of 0 for an archive read at once.
    pub done: u64,
    pub of: u64,
    /// What the import answered (`imported`, `merged`, `skipped`, …).
    pub result: Value,
    pub error: String,
    /// Seconds since 1970.
    pub started: u64,
    pub finished: u64,
}

/// An uploaded file waiting for its import.
struct Task {
    id: u64,
    path: PathBuf,
    token: String,
}

/// The uploads of the server and the one worker that imports them in turn.
pub struct Uploads {
    config: Config,
    libraries: crate::master_data::Libraries,
    jobs: Mutex<Vec<Job>>,
    next: Mutex<u64>,
    queue: Mutex<Option<mpsc::Sender<Task>>>,
}

impl Uploads {
    /// The uploads of `config`, imported with the symbol `libraries`; files left in its
    /// folder by an earlier run are removed.
    pub fn new(config: Config, libraries: crate::master_data::Libraries) -> std::io::Result<Arc<Uploads>> {
        std::fs::create_dir_all(&config.dir)?;
        for entry in std::fs::read_dir(&config.dir)?.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
        Ok(Arc::new(Uploads { config, libraries, jobs: Mutex::default(), next: Mutex::new(1), queue: Mutex::default() }))
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The EPLAN symbol libraries the imports use.
    pub fn libraries(&self) -> &crate::master_data::Libraries {
        &self.libraries
    }

    /// Notes a new upload of `name` by `user` and gives it and the file to write it to.
    pub fn begin(&self, name: &str, user: &str) -> (Job, PathBuf) {
        let id = {
            let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
            *next += 1;
            *next - 1
        };
        let job = Job {
            id,
            name: name.into(),
            user: user.into(),
            bytes: 0,
            state: JobState::Uploading,
            done: 0,
            of: 0,
            result: Value::Null,
            error: String::new(),
            started: crate::storage::now(),
            finished: 0,
        };
        let mut jobs = self.jobs();
        jobs.insert(0, job.clone());
        // The oldest finished jobs make room.
        while jobs.len() > KEPT_JOBS {
            match jobs.iter().rposition(|j| matches!(j.state, JobState::Done | JobState::Failed)) {
                Some(i) => drop(jobs.remove(i)),
                None => break,
            }
        }
        (job, self.config.dir.join(format!("{id}.edz")))
    }

    fn jobs(&self) -> std::sync::MutexGuard<'_, Vec<Job>> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn update(&self, id: u64, f: impl FnOnce(&mut Job)) {
        if let Some(job) = self.jobs().iter_mut().find(|j| j.id == id) {
            f(job);
        }
    }

    pub fn received(&self, id: u64, bytes: u64) {
        self.update(id, |j| j.bytes = bytes);
    }

    /// The upload or import of `id` failed.
    pub fn failed(&self, id: u64, error: &str) {
        self.update(id, |j| {
            j.state = JobState::Failed;
            j.error = error.into();
            j.finished = crate::storage::now();
        });
    }

    /// The jobs, newest first.
    pub fn list(&self) -> Vec<Job> {
        self.jobs().clone()
    }

    pub fn job(&self, id: u64) -> Option<Job> {
        self.jobs().iter().find(|j| j.id == id).cloned()
    }

    /// Queues the file of upload `id` for its import with the token of its user; the
    /// worker is started with the first.
    pub fn queue(self: &Arc<Self>, id: u64, path: PathBuf, token: String) {
        self.update(id, |j| j.state = JobState::Waiting);
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        let task = Task { id, path, token };
        // A worker that ended (it cannot, but then) gives the task back: a new one starts.
        let task = match queue.as_ref() {
            Some(q) => match q.send(task) {
                Ok(()) => return,
                Err(mpsc::SendError(task)) => task,
            },
            None => task,
        };
        let (send, receive) = mpsc::channel();
        let _ = send.send(task);
        *queue = Some(send);
        let uploads = self.clone();
        std::thread::spawn(move || {
            for task in receive {
                uploads.import(task);
            }
        });
    }

    /// Runs the importer for one file and notes its progress and result.
    fn import(&self, task: Task) {
        self.update(task.id, |j| j.state = JobState::Running);
        let outcome = self.run(&task);
        let _ = std::fs::remove_file(&task.path);
        match outcome {
            Ok(result) => self.update(task.id, |j| {
                j.state = JobState::Done;
                j.result = result;
                j.done = j.of;
                j.finished = crate::storage::now();
            }),
            Err(error) => {
                log::warn!("import of upload {} failed: {error}", task.id);
                self.failed(task.id, &error);
            }
        }
    }

    fn run(&self, task: &Task) -> Result<Value, String> {
        let mut child = command(&self.config, &task.path, &task.token, &self.libraries.sources())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start the importer {}: {e}", self.config.importer.display()))?;
        let mut stdout = child.stdout.take().expect("piped");
        let reader = std::thread::spawn(move || {
            let mut out = String::new();
            let _ = stdout.read_to_string(&mut out);
            out
        });
        let mut last = String::new();
        for line in BufReader::new(child.stderr.take().expect("piped")).lines().map_while(Result::ok) {
            match progress(&line) {
                Some((done, of)) => self.update(task.id, |j| (j.done, j.of) = (done, of)),
                None if !line.trim().is_empty() => last = line,
                None => {}
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        let out = reader.join().unwrap_or_default();
        answer(status.success(), &out, &last)
    }
}

/// The file of an upload while it arrives. Dropped before [`Arriving::keep`] (the upload
/// failed, or the request was dropped because its client went away), it removes the file
/// and fails the job that is still uploading.
pub struct Arriving {
    uploads: Arc<Uploads>,
    id: u64,
    path: PathBuf,
    kept: bool,
}

impl Arriving {
    pub fn new(uploads: Arc<Uploads>, id: u64, path: PathBuf) -> Arriving {
        Arriving { uploads, id, path, kept: false }
    }

    /// The file arrived whole: it stays for its import.
    pub fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for Arriving {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        let _ = std::fs::remove_file(&self.path);
        if self.uploads.job(self.id).is_some_and(|j| j.state == JobState::Uploading) {
            self.uploads.failed(self.id, "the upload broke off");
        }
    }
}

/// The command that imports `path` into the server of `config` with `token` and the symbol
/// library exports `libraries`: the token in the environment, where other users of the
/// machine do not see it.
pub fn command(config: &Config, path: &Path, token: &str, libraries: &[PathBuf]) -> std::process::Command {
    let mut c = std::process::Command::new(&config.importer);
    c.env("OPENECRAFT_SERVER", &config.server).env("OPENECRAFT_TOKEN", token).arg("parts_import").arg("--path").arg(path);
    if !libraries.is_empty() {
        let list: Vec<String> = libraries.iter().map(|p| p.display().to_string()).collect();
        c.arg("--master_data").arg(list.join(";"));
    }
    c
}

/// A progress line of the importer (`progress <done> <of>`).
pub fn progress(line: &str) -> Option<(u64, u64)> {
    let mut words = line.trim().strip_prefix("progress ")?.split_whitespace();
    let done = words.next()?.parse().ok()?;
    let of = words.next()?.parse().ok()?;
    words.next().is_none().then_some((done, of))
}

/// The result of the importer: its JSON answer, or the error it wrote last.
fn answer(success: bool, out: &str, last_error: &str) -> Result<Value, String> {
    let json = out.find('{').and_then(|i| serde_json::from_str::<Value>(out[i..].trim()).ok());
    match (success, json) {
        (true, Some(v)) => Ok(v),
        (true, None) => Err(format!("the importer gave no result: {}", out.trim())),
        (false, _) => Err(if last_error.trim().is_empty() { out.trim().to_string() } else { last_error.trim().to_string() }),
    }
}

/// The name of an uploaded EDZ file without folders; other files are refused.
pub fn file_name(name: &str) -> Result<String, String> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if name.len() <= 4 || !name.to_ascii_lowercase().ends_with(".edz") {
        return Err("only EDZ files (.edz) can be uploaded".into());
    }
    Ok(name.to_string())
}

/// The importer beside the server program (`openecraft-cli`).
pub fn default_importer() -> PathBuf {
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    dir.join(format!("openecraft-cli{}", std::env::consts::EXE_SUFFIX))
}

/// The address the importer reaches a server listening on `bind` at.
pub fn local_address(bind: std::net::SocketAddr) -> String {
    let ip = bind.ip();
    if ip.is_unspecified() {
        let local: std::net::IpAddr = if ip.is_ipv4() { [127, 0, 0, 1].into() } else { std::net::Ipv6Addr::LOCALHOST.into() };
        format!("http://{}", std::net::SocketAddr::new(local, bind.port()))
    } else {
        format!("http://{bind}")
    }
}

#[cfg(test)]
mod tests;
