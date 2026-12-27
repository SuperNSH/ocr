use std::future::Future;

use nsh_ocr::ImageInput;

pub const UPRIGHT: &[u8] = include_bytes!("../fixtures/hello-ocr.png");

pub fn encoded(bytes: &[u8]) -> ImageInput {
    ImageInput::Encoded(bytes.to_vec())
}

pub fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(future)
}

#[cfg(target_os = "linux")]
pub fn load_models() {
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| {
        let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/demo/assets");
        let read = |file: &str| {
            std::fs::read(format!("{directory}/{file}"))
                .expect("run examples/demo/fetch-models.sh first")
        };
        nsh_ocr::use_ocrs_models(read("text-detection.onnx"), read("text-recognition.onnx"))
            .expect("the models load");
    });
}

#[cfg(not(target_os = "linux"))]
pub fn load_models() {}
