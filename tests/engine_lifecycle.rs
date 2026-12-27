#![cfg(any(target_vendor = "apple", target_os = "windows", target_os = "linux"))]

mod engine_support;

use engine_support::{UPRIGHT, block_on, encoded, load_models};
use nsh_ocr::TextRecognizer;

#[test]
fn closing_one_recognizer_leaves_the_next_one_working() {
    load_models();
    block_on(async {
        TextRecognizer::new().close().await;
        let text = TextRecognizer::new()
            .process_image(&encoded(UPRIGHT), &Default::default())
            .await
            .expect("a new recognizer still recognizes");
        assert!(
            text.text.to_uppercase().contains("HELLO"),
            "{:?}",
            text.text
        );
    });
}
