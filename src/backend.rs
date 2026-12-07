use std::{future::Future, pin::Pin};

use crate::{
    error::OcrError, input::ImageInput, options::RecognitionOptions, text::RecognizedText,
};

pub type BackendFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

pub type RecognitionDone = Box<dyn FnOnce(Result<RecognizedText, OcrError>) + Send>;

pub trait Backend: Send + Sync {
    fn supported_languages(&self) -> BackendFuture<'_, Result<Vec<String>, OcrError>>;

    fn start_recognition(
        &self,
        image: &ImageInput,
        options: &RecognitionOptions,
        done: RecognitionDone,
    ) -> Result<(), OcrError>;

    fn cancel_recognition(&self);
}
