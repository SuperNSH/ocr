use nsh_base::theme;
use nsh_core::element::desktop::window;
use nsh_core::prelude::*;
use nsh_ocr::{ImageInput, RecognitionOptions, TextRecognizer};

#[native_module("rust-app/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[component]
pub fn App() -> impl IntoElement {
    window()
        .id("main")
        .content(|| screen(TextRecognizer::new()))
}

fn sample_image() -> ImageInput {
    ImageInput::Rgba {
        width: 2,
        height: 1,
        data: vec![0, 0, 0, 255, 255, 255, 255, 255],
    }
}

pub fn screen(recognizer: TextRecognizer) -> impl IntoElement {
    let owner = Owner::current();
    let status = signal("idle".to_owned());
    let inflight = stored(None::<Spawned<()>>);

    let on_recognize = {
        move || {
            let recognizer = recognizer.clone();
            status.set("recognizing".to_owned());
            let task = owner.run(|| {
                spawn(async move {
                    let answer = recognizer
                        .process_image(&sample_image(), &RecognitionOptions::default())
                        .await;
                    match answer {
                        Ok(text) if text.text.is_empty() => status.set("no text found".to_owned()),
                        Ok(text) => status.set(text.text.replace('\n', " ")),
                        Err(error) => status.set(error.code().to_owned()),
                    }
                })
            });
            drop(inflight.replace(Some(task)));
        }
    };

    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_6()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(text("nsh-ocr"))
        .child(text(move || status.get()))
        .child(
            view()
                .test_id("recognize")
                .role(AccessibilityRole::Button)
                .label("Recognize")
                .on_press(on_recognize)
                .child(text("Recognize")),
        )
}
