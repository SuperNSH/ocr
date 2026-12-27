---
title: Recognizing Text
summary: Inputs, options, the result tree, errors and tests.
---

## Images

```tsx
import type { ImageInput } from "nsh-ocr";

export const fromFile: ImageInput = { path: "/tmp/receipt.png" };

export const fromPixels: ImageInput = { width: 1, height: 1, data: new Uint8Array(4) };
```
```rust
use nsh_ocr::ImageInput;

pub fn from_file(path: &str) -> std::io::Result<ImageInput> {
    std::fs::read(path).map(ImageInput::Encoded)
}

pub fn from_pixels() -> ImageInput {
    ImageInput::Rgba {
        width: 1,
        height: 1,
        data: vec![0; 4],
    }
}
```

RGBA data must be exactly width times height times 4 bytes. A path is read by the native side, and a file it cannot read fails with `ERR_OCR_IO_FAILED`.

## Script and timeout

The script defaults to Latin. Without a timeout, a call waits for the engine.

```tsx
import { asOcrError, TextRecognizer, type ImageInput } from "nsh-ocr";

export async function readJapanese(image: ImageInput) {
  const recognizer = new TextRecognizer({ script: "japanese" });
  try {
    return (await recognizer.processImage(image, { timeoutMs: 10_000 })).text;
  } catch (error: unknown) {
    if (asOcrError(error).code === "ERR_OCR_UNSUPPORTED_LANGUAGE") return null;
    throw error;
  }
}
```
```rust
use nsh_ocr::{ImageInput, OcrError, RecognitionOptions, Script, TextRecognizer};

pub async fn read_japanese(
    recognizer: &TextRecognizer,
    image: &ImageInput,
) -> Result<Option<String>, OcrError> {
    let mut options = RecognitionOptions::default();
    options.script = Script::Japanese;
    options.timeout_ms = Some(10_000);
    match recognizer.process_image(image, &options).await {
        Ok(recognized) => Ok(Some(recognized.text)),
        Err(error) if error.code() == "ERR_OCR_UNSUPPORTED_LANGUAGE" => Ok(None),
        Err(error) => Err(error),
    }
}
```

The Rust variant for Devanagari is spelled `Script::Devanagiri`. TSX uses `"devanagari"`. The Rust timeout is ignored on the web.

## The result tree

```tsx
import type { RecognizedText } from "nsh-ocr";

export function lineBoxes(recognized: RecognizedText) {
  return recognized.blocks.flatMap((block) =>
    block.lines.map((line) => ({ text: line.text, box: line.boundingBox })),
  );
}
```
```rust
use nsh_ocr::{RecognizedText, Rect};

pub fn line_boxes(recognized: &RecognizedText) -> Vec<(String, Rect)> {
    recognized
        .blocks
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| (line.text.clone(), line.bounding_box))
        .collect()
}
```

| Engine | What you get |
|---|---|
| Apple | One block of lines with line confidence. No words or symbols. |
| Windows | One block of lines and words. No symbols, confidence or angle. |
| Android | ML Kit's blocks, lines, words and symbols, with confidence and angle where it gives them. |
| ocrs | One block of lines, words and characters. No confidence or angle. |

## Test without an engine

The fake and memory backends hold each call until you finish it.

```tsx
import { TextRecognizer } from "nsh-ocr";
import { memoryBackend } from "nsh-ocr/memory";

export async function fakeRead() {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const pending = recognizer.processImage({ encoded: new Uint8Array([1]) });
  backend.finishRecognition({ text: "HELLO", blocks: [] });
  return (await pending).text;
}
```
```rust
use nsh_ocr::{FakeBackend, RecognizedText, TextRecognizer};

pub fn fake_recognizer() -> (FakeBackend, TextRecognizer) {
    let fake = FakeBackend::new();
    let recognizer = TextRecognizer::with_backend(fake.clone());
    (fake, recognizer)
}

pub fn answer(fake: &FakeBackend) -> bool {
    fake.finish_recognition(Ok(RecognizedText {
        text: "HELLO".to_owned(),
        blocks: Vec::new(),
    }))
}
```
