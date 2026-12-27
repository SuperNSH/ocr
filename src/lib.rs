mod backend;
mod error;
mod fake;
mod geometry;
mod input;
mod language;
mod native;
mod options;
mod platform;
mod recognizer;
mod text;

use nsh_core::prelude::*;

pub use backend::{Backend, BackendFuture, CancelCall, RecognitionDone};
pub use error::{ErrorKind, OcrError};
pub use fake::FakeBackend;
pub use input::ImageInput;
pub use native::{
    NativeImageInput, NativeRecognitionOptions, NativeRecognizedText, NativeTextBlock,
    NativeTextElement, NativeTextLine, NativeTextRecognizer, NativeTextSymbol,
};
pub use options::{RecognitionOptions, Script};
pub use recognizer::TextRecognizer;
pub use text::{Point, RecognizedText, Rect, TextBlock, TextElement, TextLine, TextSymbol};

#[native_module("nsh-ocr/native")]
fn native(registry: &mut Registry) {
    registry.class::<NativeTextRecognizer>();
}

#[cfg(any(target_os = "linux", target_os = "android", target_arch = "wasm32"))]
pub use platform::ocrs::{OcrsBackend, use_ocrs_models};
