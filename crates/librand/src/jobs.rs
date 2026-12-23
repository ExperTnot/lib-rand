//! Work off the UI thread, done one job after the other.

use futures::{
    StreamExt,
    channel::{mpsc, oneshot},
};
use gpui_kit::BackgroundExecutor;

type Job = Box<dyn FnOnce() + Send>;

/// A queue of blocking jobs (disk, database) that run in order on a background thread.
#[derive(Debug, Clone)]
pub struct Jobs {
    queue: mpsc::UnboundedSender<Job>,
}

impl Jobs {
    #[must_use]
    pub fn new(executor: &BackgroundExecutor) -> Self {
        let (queue, mut jobs) = mpsc::unbounded::<Job>();
        executor
            .spawn(async move {
                while let Some(job) = jobs.next().await {
                    job();
                }
            })
            .detach();
        Self { queue }
    }

    /// Runs `job` after everything posted before it.
    pub fn post(&self, job: impl FnOnce() + Send + 'static) {
        // Fails only once the executor is gone, when the app has ended.
        let _ = self.queue.unbounded_send(Box::new(job));
    }

    /// Like [`Jobs::post`], with an answer; `None` when the job did not get to run.
    pub fn run<R: Send + 'static, J: FnOnce() -> R + Send + 'static>(
        &self,
        job: J,
    ) -> impl Future<Output = Option<R>> + use<R, J> {
        let (sender, answer) = oneshot::channel();
        self.post(move || {
            // The asker may have lost interest.
            let _ = sender.send(job());
        });
        async move { answer.await.ok() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parking_lot::Mutex;
    use std::sync::Arc;

    #[gpui_kit::test]
    async fn jobs_run_in_order(cx: &mut gpui_kit::TestAppContext) {
        let jobs = Jobs::new(&cx.executor());
        let seen = Arc::new(Mutex::new(Vec::new()));
        for number in 0..5 {
            let seen = Arc::clone(&seen);
            jobs.post(move || seen.lock().push(number));
        }
        let answer = jobs.run(|| 42).await;
        assert_eq!(answer, Some(42));
        assert_eq!(*seen.lock(), [0, 1, 2, 3, 4]);
    }
}
