use std::future::Future;

use nsh_ocr::{ImageInput, OcrError, RecognitionOptions, RecognizedText, TextRecognizer};

pub fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(future)
}

pub async fn settle(ready: impl Fn() -> bool) {
    for _ in 0..1000 {
        if ready() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the call never reached the backend");
}

pub fn image() -> ImageInput {
    ImageInput::Encoded(vec![1, 2, 3, 4])
}

pub fn sample_text(label: &str) -> RecognizedText {
    RecognizedText {
        text: label.to_owned(),
        blocks: Vec::new(),
    }
}

pub fn spawn_process(
    recognizer: &TextRecognizer,
    image: &ImageInput,
    options: &RecognitionOptions,
) -> tokio::task::JoinHandle<Result<RecognizedText, OcrError>> {
    let recognizer = recognizer.clone();
    let image = image.clone();
    let options = options.clone();
    tokio::spawn(async move { recognizer.process_image(&image, &options).await })
}

pub fn expect_error<T>(answer: Result<T, OcrError>) -> OcrError {
    match answer {
        Ok(_) => panic!("the call resolved with text, not an error"),
        Err(error) => error,
    }
}
