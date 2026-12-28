use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

use crate::backend::CancelCall;

type Hook = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct State {
    stopped: AtomicBool,
    hooks: Mutex<Vec<Hook>>,
}

#[derive(Clone, Default)]
pub(crate) struct Stop(Arc<State>);

impl Stop {
    pub fn stop(&self) {
        let hooks = {
            let mut hooks = self.0.hooks.lock().unwrap_or_else(PoisonError::into_inner);
            self.0.stopped.store(true, Ordering::SeqCst);
            std::mem::take(&mut *hooks)
        };
        for hook in hooks {
            hook();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.0.stopped.load(Ordering::SeqCst)
    }

    #[cfg(any(
        all(test, not(target_arch = "wasm32")),
        target_vendor = "apple",
        target_os = "android",
        target_os = "windows"
    ))]
    pub fn on_stop(&self, hook: impl FnOnce() + Send + 'static) {
        let mut hooks = self.0.hooks.lock().unwrap_or_else(PoisonError::into_inner);
        if self.is_stopped() {
            drop(hooks);
            hook();
        } else {
            hooks.push(Box::new(hook));
        }
    }

    pub fn canceller(&self) -> CancelCall {
        let stop = self.clone();
        Box::new(move || stop.stop())
    }
}

#[cfg(not(target_arch = "wasm32"))]
type Answer = Result<crate::text::RecognizedText, crate::error::OcrError>;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run_bounded(
    work: impl FnOnce(&Stop) -> Answer + Send + 'static,
    done: crate::backend::RecognitionDone,
) -> Result<CancelCall, crate::error::OcrError> {
    run_within(super::ENGINE_LIMIT, work, done)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_within(
    limit: std::time::Duration,
    work: impl FnOnce(&Stop) -> Answer + Send + 'static,
    done: crate::backend::RecognitionDone,
) -> Result<CancelCall, crate::error::OcrError> {
    use std::sync::mpsc::{RecvTimeoutError, channel};

    use crate::error::{ErrorKind, OcrError};

    fn failed() -> OcrError {
        OcrError::new(ErrorKind::Backend)
    }

    let stop = Stop::default();
    let canceller = stop.canceller();
    std::thread::Builder::new()
        .name("nsh-ocr-wait".to_owned())
        .spawn(move || {
            let (sender, receiver) = channel();
            let worker_stop = stop.clone();
            let worker = std::thread::Builder::new()
                .name("nsh-ocr-recognition".to_owned())
                .spawn(move || {
                    let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        work(&worker_stop)
                    }));
                    let _ = sender.send(answer.unwrap_or_else(|_| Err(failed())));
                });
            if worker.is_err() {
                done(Err(failed()));
                return;
            }
            done(match receiver.recv_timeout(limit) {
                Ok(answer) => answer,
                Err(RecvTimeoutError::Timeout) => {
                    stop.stop();
                    Err(OcrError::new(ErrorKind::Timeout))
                }
                Err(RecvTimeoutError::Disconnected) => Err(failed()),
            });
        })
        .map_err(|_| failed())?;
    Ok(canceller)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use super::*;
    use crate::{error::ErrorKind, text::RecognizedText};

    const PATIENCE: Duration = Duration::from_secs(30);

    #[test]
    fn a_stop_runs_each_hook_once_even_when_added_late() {
        let stop = Stop::default();
        let (sender, ran) = channel();
        let early = sender.clone();
        stop.on_stop(move || early.send("early").unwrap());
        assert!(!stop.is_stopped());
        stop.canceller()();
        stop.stop();
        stop.on_stop(move || sender.send("late").unwrap());
        assert!(stop.is_stopped());
        assert_eq!(ran.iter().collect::<Vec<_>>(), ["early", "late"]);
    }

    fn answer_of(limit: Duration, work: impl FnOnce(&Stop) -> Answer + Send + 'static) -> Answer {
        let (sender, answer) = channel();
        let done = Box::new(move |result| sender.send(result).unwrap());
        let _canceller = run_within(limit, work, done).unwrap();
        answer.recv_timeout(PATIENCE).expect("done was called")
    }

    #[test]
    fn work_that_finishes_answers_with_its_result() {
        let answer = answer_of(PATIENCE, |_| Ok(RecognizedText::default()));
        assert_eq!(answer, Ok(RecognizedText::default()));
    }

    #[test]
    fn work_that_panics_answers_backend() {
        let answer = answer_of(PATIENCE, |_| panic!("the engine broke"));
        assert_eq!(answer.unwrap_err().kind(), ErrorKind::Backend);
    }

    #[test]
    fn work_that_never_finishes_times_out_and_is_stopped() {
        let (sender, stopped) = channel();
        let answer = answer_of(Duration::from_millis(50), move |stop| {
            while !stop.is_stopped() {
                std::thread::sleep(Duration::from_millis(5));
            }
            sender.send(()).unwrap();
            std::thread::sleep(PATIENCE);
            Ok(RecognizedText::default())
        });
        assert_eq!(answer.unwrap_err().kind(), ErrorKind::Timeout);
        stopped.recv_timeout(PATIENCE).expect("the work was told");
    }

    #[test]
    fn a_canceller_stops_the_work_it_started() {
        let (sender, answer) = channel();
        let done = Box::new(move |result| sender.send(result).unwrap());
        let cancel = run_within(
            PATIENCE,
            |stop| {
                while !stop.is_stopped() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(crate::error::OcrError::new(ErrorKind::Cancelled))
            },
            done,
        )
        .unwrap();
        cancel();
        let answer: Answer = answer.recv_timeout(PATIENCE).unwrap();
        assert_eq!(answer.unwrap_err().kind(), ErrorKind::Cancelled);
    }
}
