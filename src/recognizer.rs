use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
};

#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use tokio::sync::oneshot;

use crate::{
    backend::{Backend, CancelCall, RecognitionDone},
    error::{ErrorKind, OcrError},
    input::ImageInput,
    options::RecognitionOptions,
    text::RecognizedText,
};

type Answer = Result<RecognizedText, OcrError>;

struct Call {
    sender: oneshot::Sender<Answer>,
    cancel: Option<CancelCall>,
}

#[derive(Default)]
struct Pending {
    next_id: u64,
    calls: HashMap<u64, Call>,
    closed: bool,
}

struct Shared {
    backend: Arc<dyn Backend>,
    pending: Mutex<Pending>,
}

impl Shared {
    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self, generation: u64) -> Option<Call> {
        self.pending().calls.remove(&generation)
    }
}

#[derive(Clone)]
pub struct TextRecognizer {
    shared: Arc<Shared>,
}

impl TextRecognizer {
    pub fn new() -> Self {
        static PLATFORM: OnceLock<Arc<dyn Backend>> = OnceLock::new();
        Self::from_arc(Arc::clone(
            PLATFORM.get_or_init(crate::platform::default_backend),
        ))
    }

    pub fn with_backend(backend: impl Backend + 'static) -> Self {
        Self::from_arc(Arc::new(backend))
    }

    fn from_arc(backend: Arc<dyn Backend>) -> Self {
        Self {
            shared: Arc::new(Shared {
                backend,
                pending: Mutex::new(Pending::default()),
            }),
        }
    }

    pub async fn supported_languages(&self) -> Result<Vec<String>, OcrError> {
        self.shared.backend.supported_languages().await
    }

    pub async fn process_image(
        &self,
        image: &ImageInput,
        options: &RecognitionOptions,
    ) -> Result<RecognizedText, OcrError> {
        image.validate()?;
        options.validate()?;
        let (sender, receiver) = oneshot::channel();
        let generation = {
            let mut pending = self.shared.pending();
            if pending.closed {
                return Err(OcrError::new(ErrorKind::Closed));
            }
            let generation = pending.next_id;
            pending.next_id += 1;
            let call = Call {
                sender,
                cancel: None,
            };
            pending.calls.insert(generation, call);
            generation
        };
        let mut owner = Owner {
            shared: Arc::clone(&self.shared),
            generation,
            armed: true,
        };
        let shared = Arc::clone(&self.shared);
        let done: RecognitionDone = Box::new(move |answer| answered(&shared, generation, answer));
        match self.shared.backend.start_cancellable(image, options, done) {
            Ok(Some(cancel)) => self.keep(generation, cancel),
            Ok(None) => {}
            Err(error) => {
                owner.armed = false;
                self.shared.take(generation);
                return Err(error);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let answer = match options.timeout_ms {
            Some(timeout_ms) => {
                tokio::select! {
                    answer = receiver => answer,
                    _ = tokio::time::sleep(Duration::from_millis(timeout_ms)) => {
                        owner.armed = false;
                        if let Some(cancel) = self.shared.take(generation).and_then(|call| call.cancel) {
                            cancel();
                        }
                        Ok(Err(OcrError::new(ErrorKind::Timeout)))
                    }
                }
            }
            None => receiver.await,
        };
        #[cfg(target_arch = "wasm32")]
        let answer = receiver.await;
        owner.armed = false;
        answer.unwrap_or_else(|_| Err(OcrError::new(ErrorKind::Backend)))
    }

    fn keep(&self, generation: u64, cancel: CancelCall) {
        let finished = match self.shared.pending().calls.get_mut(&generation) {
            Some(call) => {
                call.cancel = Some(cancel);
                None
            }
            None => Some(cancel),
        };
        if let Some(cancel) = finished {
            cancel();
        }
    }

    pub async fn cancel(&self) -> bool {
        self.resolve_pending(ErrorKind::Cancelled)
    }

    pub async fn close(&self) {
        let first = {
            let mut pending = self.shared.pending();
            !std::mem::replace(&mut pending.closed, true)
        };
        if first {
            self.resolve_pending(ErrorKind::Cancelled);
        }
    }

    fn resolve_pending(&self, kind: ErrorKind) -> bool {
        let calls: Vec<Call> = self
            .shared
            .pending()
            .calls
            .drain()
            .map(|(_, call)| call)
            .collect();
        if calls.is_empty() {
            return false;
        }
        let mut unnamed = false;
        for call in calls {
            let _ = call.sender.send(Err(OcrError::new(kind)));
            match call.cancel {
                Some(cancel) => cancel(),
                None => unnamed = true,
            }
        }
        if unnamed {
            self.shared.backend.cancel_recognition();
        }
        true
    }
}

impl Default for TextRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

fn answered(shared: &Shared, generation: u64, answer: Answer) {
    if let Some(call) = shared.take(generation) {
        let _ = call.sender.send(answer);
    }
}

struct Owner {
    shared: Arc<Shared>,
    generation: u64,
    armed: bool,
}

impl Drop for Owner {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        match self.shared.take(self.generation).map(|call| call.cancel) {
            Some(Some(cancel)) => cancel(),
            Some(None) => self.shared.backend.cancel_recognition(),
            None => {}
        }
    }
}
