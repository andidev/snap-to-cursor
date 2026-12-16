//! Background jobs that write a take's per-source sound files after the
//! editor has opened. One thread per take folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use tokio::sync::watch;

struct Job {
    cancel: AtomicBool,
    remove: AtomicBool,
    result: Mutex<Option<Result<(), String>>>,
    ended: Condvar,
}

pub struct SidecarJobs {
    jobs: Mutex<HashMap<PathBuf, Arc<Job>>>,
    done: watch::Sender<u64>,
}

impl Default for SidecarJobs {
    fn default() -> Self {
        Self::new()
    }
}

fn remove_folder(dir: &Path) {
    if let Err(e) = std::fs::remove_dir_all(dir) {
        if e.kind() != std::io::ErrorKind::NotFound {
            eprintln!("removing {} failed: {e}", dir.display());
        }
    }
}

type Work = Box<dyn FnOnce(&AtomicBool) -> anyhow::Result<()> + Send>;

/// Runs the job's `work` and ends the job: a panic counts as a failure; the
/// result is stored, the folder removed if asked, waiters woken, the counter
/// bumped.
fn run(slot: &Mutex<Option<(Arc<Job>, PathBuf, Work)>>, done: &watch::Sender<u64>) {
    let Some((job, dir, work)) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let r = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&job.cancel))) {
        Ok(r) => r.map_err(|e| format!("{e:#}")),
        Err(_) => Err("the sidecar job panicked".to_string()),
    };
    // Store the result and read `remove` under one lock, so a `remove_dir`
    // racing the end either sees the job running (and we see its flag) or
    // sees it ended (and removes the folder itself).
    let remove = {
        let mut res = job.result.lock().unwrap_or_else(|e| e.into_inner());
        *res = Some(r);
        job.remove.load(Ordering::SeqCst)
    };
    if remove {
        remove_folder(&dir);
    }
    job.ended.notify_all();
    done.send_modify(|n| *n += 1);
}

impl SidecarJobs {
    pub fn new() -> Self {
        Self {
            jobs: Mutex::new(HashMap::new()),
            done: watch::channel(0).0,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Arc<Job>>> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `work` on a thread. It always runs, even when `remove_dir` came
    /// first (then `cancel` is already set): the recorder cleans up its
    /// leftover pieces only when it is called.
    pub fn start(
        &self,
        dir: PathBuf,
        work: impl FnOnce(&AtomicBool) -> anyhow::Result<()> + Send + 'static,
    ) {
        let work: Work = Box::new(work);
        let job = Arc::new(Job {
            cancel: AtomicBool::new(false),
            remove: AtomicBool::new(false),
            result: Mutex::new(None),
            ended: Condvar::new(),
        });
        self.lock().insert(dir.clone(), job.clone());
        let done = self.done.clone();
        // One ending path (`run`) for every case. If the thread can't be
        // spawned, `run` happens inline: `work` still runs and the job ends.
        let slot = Arc::new(Mutex::new(Some((job, dir, work))));
        let (slot2, done2) = (slot.clone(), done.clone());
        let spawned = std::thread::Builder::new()
            .name("rec-sidecars".into())
            .spawn(move || run(&slot2, &done2));
        if let Err(e) = spawned {
            eprintln!("starting the sidecar job failed: {e}");
            run(&slot, &done);
        }
    }

    /// `Ok(())` when there is no job for `dir`; else waits for it and
    /// returns its result.
    pub fn wait(&self, dir: &Path) -> Result<(), String> {
        let Some(job) = self.lock().get(dir).cloned() else {
            return Ok(());
        };
        let mut r = job.result.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(res) = r.as_ref() {
                return res.clone();
            }
            r = job.ended.wait(r).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub fn running(&self, dir: &Path) -> bool {
        self.lock().get(dir).is_some_and(|j| {
            j.result.lock().unwrap_or_else(|e| e.into_inner()).is_none()
        })
    }

    /// Cancels the job and has its thread remove the folder when it ends;
    /// with no running job, removes the folder now. A deferred removal marks
    /// the folder `discarded`, so a quit before the job ends doesn't bring
    /// the take back: launch removes marked folders.
    pub fn remove_dir(&self, dir: &Path) {
        let mut jobs = self.lock();
        if let Some(job) = jobs.get(dir).cloned() {
            let res = job.result.lock().unwrap_or_else(|e| e.into_inner());
            if res.is_none() {
                job.cancel.store(true, Ordering::SeqCst);
                job.remove.store(true, Ordering::SeqCst);
                let _ = std::fs::write(dir.join(crate::recording::sidecar::DISCARDED), b"");
                return;
            }
            drop(res);
            jobs.remove(dir);
        }
        drop(jobs);
        remove_folder(dir);
    }

    /// Bumped once per ended job (finished, failed or cancelled).
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.done.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::sync::atomic::Ordering;

    #[test]
    fn wait_returns_at_once_without_a_job() {
        let jobs = SidecarJobs::new();
        assert_eq!(jobs.wait(Path::new("/nonexistent/take")), Ok(()));
    }

    #[test]
    fn wait_blocks_until_the_job_ends_and_gives_its_result() {
        let jobs = Arc::new(SidecarJobs::new());
        let dir = tempfile::tempdir().unwrap();
        let (go, gate) = mpsc::channel::<()>();
        jobs.start(dir.path().to_path_buf(), move |_| {
            gate.recv().unwrap();
            Err(anyhow::anyhow!("no"))
        });
        assert!(jobs.running(dir.path()));
        let (tx, rx) = mpsc::channel();
        let (j, d) = (jobs.clone(), dir.path().to_path_buf());
        std::thread::spawn(move || tx.send(j.wait(&d)).unwrap());
        assert!(rx.recv_timeout(std::time::Duration::from_millis(100)).is_err());
        go.send(()).unwrap();
        let r = rx.recv().unwrap();
        assert!(r.unwrap_err().contains("no"));
        assert!(!jobs.running(dir.path()));
    }

    #[test]
    fn remove_dir_while_running_cancels_and_the_job_removes_the_folder() {
        let jobs = SidecarJobs::new();
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("take");
        std::fs::create_dir(&dir).unwrap();
        let (go, gate) = mpsc::channel::<()>();
        let (saw_tx, saw_rx) = mpsc::channel::<bool>();
        let mut rx = jobs.subscribe();
        jobs.start(dir.clone(), move |cancel| {
            gate.recv().unwrap();
            saw_tx.send(cancel.load(Ordering::SeqCst)).unwrap();
            Ok(())
        });
        assert!(jobs.running(&dir));
        jobs.remove_dir(&dir);
        assert!(dir.exists());
        // A quit before the job ends leaves the folder marked for launch to remove.
        assert!(dir.join(crate::recording::sidecar::DISCARDED).is_file());
        go.send(()).unwrap();
        assert!(saw_rx.recv().unwrap());
        let _ = jobs.wait(&dir);
        while *rx.borrow_and_update() == 0 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!dir.exists());
    }

    #[test]
    fn remove_dir_without_a_job_removes_at_once() {
        let jobs = SidecarJobs::new();
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("take");
        std::fs::create_dir(&dir).unwrap();
        jobs.remove_dir(&dir);
        assert!(!dir.exists());
    }

    #[test]
    fn each_ended_job_bumps_the_counter_once() {
        let jobs = SidecarJobs::new();
        let rx = jobs.subscribe();
        for n in 1..=2u64 {
            let dir = tempfile::tempdir().unwrap();
            jobs.start(dir.path().to_path_buf(), |_| Ok(()));
            let _ = jobs.wait(dir.path());
            while *rx.borrow() < n {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(*rx.borrow(), n);
        }
    }

    #[test]
    fn a_panicking_job_still_ends_with_an_error_and_removes_the_folder() {
        let jobs = SidecarJobs::new();
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("take");
        std::fs::create_dir(&dir).unwrap();
        let rx = jobs.subscribe();
        let (go, gate) = mpsc::channel::<()>();
        jobs.start(dir.clone(), move |_| {
            gate.recv().unwrap();
            panic!("boom");
        });
        jobs.remove_dir(&dir);
        go.send(()).unwrap();
        let err = jobs.wait(&dir).unwrap_err();
        assert!(err.contains("panicked"));
        while *rx.borrow() == 0 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!jobs.running(&dir));
        assert!(!dir.exists());
    }
}
