//! Worker threads for scans and for every action that changes something
//! (G-21): the window thread starts a [`Job`], shows its latest progress,
//! can cancel it and picks the result up when it is there.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::engine::common::{Control, Progress};

/// A piece of work running on its own thread.
pub struct Job<T> {
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<Progress>>>,
    result: Receiver<T>,
    lost: bool,
}

/// The worker's end of a job. When the worker ends, with a result or
/// without one, the channel is closed first and the window is asked to
/// repaint after that: the frame that follows finds the result (or learns
/// that there is none) whichever page is open, and no input is needed to
/// get that frame.
struct Finish<T> {
    sender: Option<Sender<T>>,
    repaint: egui::Context,
}

impl<T> Finish<T> {
    fn deliver(&mut self, value: T) {
        if let Some(sender) = self.sender.take() {
            // The window may be gone; then nobody waits for the value.
            let _ = sender.send(value);
        }
    }
}

impl<T> Drop for Finish<T> {
    fn drop(&mut self) {
        self.sender = None;
        self.repaint.request_repaint();
    }
}

impl<T: Send + 'static> Job<T> {
    /// Starts `work` on a new thread. `work` gets the [`Control`] to pass
    /// to the engine; the window is asked to repaint when progress arrives
    /// and when the work has ended.
    pub fn start(
        ctx: &egui::Context,
        work: impl FnOnce(&mut Control<'_>) -> T + Send + 'static,
    ) -> Job<T> {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(None));
        let (sender, result) = mpsc::channel();
        let (flag, shared) = (Arc::clone(&cancel), Arc::clone(&progress));
        let repaint_progress = ctx.clone();
        let mut finish = Finish {
            sender: Some(sender),
            repaint: ctx.clone(),
        };
        let spawned = std::thread::Builder::new()
            .name(String::from("cleancraft-worker"))
            .spawn(move || {
                let mut last_repaint = Instant::now();
                let mut on_progress = |p: &Progress| {
                    *shared.lock().unwrap_or_else(|e| e.into_inner()) = Some(p.clone());
                    // Progress can arrive thousands of times a second.
                    if last_repaint.elapsed() >= Duration::from_millis(50) {
                        last_repaint = Instant::now();
                        repaint_progress.request_repaint();
                    }
                };
                let mut control = Control::new(&flag, &mut on_progress);
                let value = work(&mut control);
                finish.deliver(value);
            });
        Job {
            cancel,
            progress,
            result,
            // If Windows refuses a new thread there will never be a result.
            lost: spawned.is_err(),
        }
    }

    /// The result, once. `Err(())` if the worker ended without one.
    pub fn poll(&mut self) -> Option<Result<T, ()>> {
        if self.lost {
            return Some(Err(()));
        }
        match self.result.try_recv() {
            Ok(value) => Some(Ok(value)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.lost = true;
                Some(Err(()))
            }
        }
    }

    /// Asks the work to stop before its next item.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// True after [`Job::cancel`].
    pub fn cancel_requested(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// The latest progress the engine reported.
    pub fn progress(&self) -> Option<Progress> {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::common::Stage;

    fn wait<T: Send + 'static>(job: &mut Job<T>) -> Result<T, ()> {
        for _ in 0..500 {
            if let Some(result) = job.poll() {
                return result;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(())
    }

    #[test]
    fn a_job_reports_progress_and_delivers_its_result() {
        let ctx = egui::Context::default();
        let mut job = Job::start(&ctx, |control| {
            control.report(&Progress::items(Stage::Scanning, "D-01", 3, Some(7)));
            42
        });
        assert_eq!(wait(&mut job), Ok(42));
        let progress = job.progress().expect("progress");
        assert_eq!(progress.items_done, 3);
        assert_eq!(progress.items_total, Some(7));
    }

    #[test]
    fn cancel_reaches_the_work() {
        let ctx = egui::Context::default();
        let (started, wait_for_start) = mpsc::channel();
        let (go, wait_for_go) = mpsc::channel::<()>();
        let mut job = Job::start(&ctx, move |control| {
            let _ = started.send(());
            let _ = wait_for_go.recv();
            control.cancelled()
        });
        wait_for_start.recv().expect("worker started");
        assert!(!job.cancel_requested());
        job.cancel();
        assert!(job.cancel_requested());
        go.send(()).expect("worker waits");
        assert_eq!(wait(&mut job), Ok(true));
    }

    /// A context that tells the test when a repaint was asked for.
    fn watched_context() -> (egui::Context, Receiver<()>) {
        let ctx = egui::Context::default();
        let (asked, repaints) = mpsc::channel();
        ctx.set_request_repaint_callback(move |_| {
            let _ = asked.send(());
        });
        (ctx, repaints)
    }

    /// The window is asked to repaint when the work has ended, and the
    /// result is there by then: the frame that follows can take it,
    /// whichever page is open.
    #[test]
    fn the_window_is_woken_when_the_result_is_there() {
        let (ctx, repaints) = watched_context();
        let mut job = Job::start(&ctx, |_control| 7);
        repaints
            .recv_timeout(Duration::from_secs(30))
            .expect("a repaint was asked for");
        assert_eq!(job.poll(), Some(Ok(7)));
    }

    /// A worker that ends without a result wakes the window as well, and
    /// the window learns that nothing will come.
    #[test]
    fn a_worker_without_a_result_wakes_the_window_too() {
        let (ctx, repaints) = watched_context();
        let mut job: Job<u8> = Job::start(&ctx, |_control| {
            // Ends the thread the way a failure inside the work would,
            // without the message a panic prints.
            std::panic::resume_unwind(Box::new(()))
        });
        repaints
            .recv_timeout(Duration::from_secs(30))
            .expect("a repaint was asked for");
        assert_eq!(job.poll(), Some(Err(())));
    }
}
