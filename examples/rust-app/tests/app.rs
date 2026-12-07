use std::sync::OnceLock;
use std::time::SystemTime;

use nsh_core::prelude::*;
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_ocr::{FakeBackend, RecognizedText, TextRecognizer};
use nsh_testing::Headless;

static FAKE: OnceLock<FakeBackend> = OnceLock::new();

fn fake() -> FakeBackend {
    FAKE.get_or_init(FakeBackend::new).clone()
}

#[component]
pub fn TestApp() -> impl IntoElement {
    rust_app::screen(TextRecognizer::with_backend(fake()))
}

#[test]
fn recognizes_through_the_fake_backend() -> Result<(), String> {
    let backend = fake();
    let config = EngineConfig {
        clock: Clock::manual(SystemTime::UNIX_EPOCH),
        ..EngineConfig::new(Root::of::<TestApp>())
    };
    let mut app = Headless::start(config).map_err(|e| format!("the engine did not start: {e}"))?;
    app.wait_for("idle")?;

    app.press("id:recognize").map_err(|e| e.to_string())?;
    app.wait_for("recognizing")?;
    assert_eq!(backend.started(), 1);

    assert!(backend.finish_recognition(Ok(RecognizedText {
        text: "HELLO OCR".to_owned(),
        blocks: Vec::new(),
    })));
    app.wait_for("HELLO OCR")?;
    Ok(())
}
