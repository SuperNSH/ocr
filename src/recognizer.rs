use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
};

#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use tokio::sync::oneshot;

use crate::{
    backend::{Backend, RecognitionDone},
    error::{ErrorKind, OcrError},
    input::ImageInput,
    options::RecognitionOptions,
    text::RecognizedText,
};

type Answer = Result<RecognizedText, OcrError>;

#[derive(Default)]
struct Pending {
    next_id: u64,
    calls: HashMap<u64, oneshot::Sender<Answer>>,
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
}

#[derive(Clone)]
pub struct TextRecognizer {
    shared: Arc<Shared>,
}

impl TextRecognizer {
    pub fn new() -> Self {
        static PLATFORM: OnceLock<TextRecognizer> = OnceLock::new();
        PLATFORM
            .get_or_init(|| Self::from_arc(crate::platform::default_backend()))
            .clone()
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
        if options.timeout_ms == Some(0) {
            return Err(OcrError::new(ErrorKind::InvalidArgument));
        }
        let (sender, receiver) = oneshot::channel();
        let generation = {
            let mut pending = self.shared.pending();
            if pending.closed {
                return Err(OcrError::new(ErrorKind::Closed));
            }
            let generation = pending.next_id;
            pending.next_id += 1;
            pending.calls.insert(generation, sender);
            generation
        };
        let shared = Arc::clone(&self.shared);
        let done: RecognitionDone = Box::new(move |answer| answered(&shared, generation, answer));
        if let Err(error) = self.shared.backend.start_recognition(image, options, done) {
            self.shared.pending().calls.remove(&generation);
            return Err(error);
        }
        let mut owner = Owner {
            shared: Arc::clone(&self.shared),
            generation,
            armed: true,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let answer = match options.timeout_ms {
            Some(timeout_ms) => {
                tokio::select! {
                    answer = receiver => answer,
                    _ = tokio::time::sleep(Duration::from_millis(timeout_ms)) => {
                        owner.armed = false;
                        deregister(&self.shared, generation);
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

    pub async fn cancel(&self) -> bool {
        self.resolve_pending(ErrorKind::Cancelled)
    }

    pub async fn close(&self) {
        let first = {
            let mut pending = self.shared.pending();
            if pending.closed {
                false
            } else {
                pending.closed = true;
                true
            }
        };
        if first {
            self.resolve_pending(ErrorKind::Cancelled);
        }
    }

    fn resolve_pending(&self, kind: ErrorKind) -> bool {
        let senders = {
            let mut pending = self.shared.pending();
            pending
                .calls
                .drain()
                .map(|(_, sender)| sender)
                .collect::<Vec<_>>()
        };
        if senders.is_empty() {
            return false;
        }
        for sender in senders {
            let _ = sender.send(Err(OcrError::new(kind)));
        }
        self.shared.backend.cancel_recognition();
        true
    }
}

impl Default for TextRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

fn answered(shared: &Shared, generation: u64, answer: Answer) {
    let sender = shared.pending().calls.remove(&generation);
    if let Some(sender) = sender {
        let _ = sender.send(answer);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn deregister(shared: &Shared, generation: u64) {
    shared.pending().calls.remove(&generation);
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
        if self
            .shared
            .pending()
            .calls
            .remove(&self.generation)
            .is_some()
        {
            self.shared.backend.cancel_recognition();
        }
    }
}
