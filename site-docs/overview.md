---
title: Overview & Installation
summary: On-device text recognition for Native Shell apps in Rust and TSX, using each platform's engine.
---

## What it is

`nsh-ocr` reads text from an image in a Native Shell app. It returns the full text plus blocks, lines, words and symbols with their positions, as far as each engine provides them. It is a supernsh library.

## Installation

In your app's directory:

```bash
nsh add nsh-ocr
```

For a Rust app:

```bash
cargo add nsh-ocr
```

The required NSH release is listed in [`nsh.json`](https://github.com/SuperNSH/ocr/blob/master/nsh.json). Linux, web and Android need extra setup: see [Platform setup](/ocr/latest/docs/guides/platform-setup/).

## Quick start

The image is encoded PNG or JPEG bytes or raw RGBA pixels. TSX also takes a file path.

```tsx
import { TextRecognizer } from "nsh-ocr";

const recognizer = new TextRecognizer();

export async function readText(png: Uint8Array) {
  const recognized = await recognizer.processImage({ encoded: png }, { script: "latin" });
  return recognized.text;
}
```
```rust
use nsh_ocr::{ImageInput, OcrError, RecognitionOptions, TextRecognizer};

pub async fn read_text(png: Vec<u8>) -> Result<String, OcrError> {
    let recognized = TextRecognizer::new()
        .process_image(&ImageInput::Encoded(png), &RecognitionOptions::default())
        .await?;
    Ok(recognized.text)
}
```

## Platform support

| Platform | Engine | Scripts | Extra setup |
|---|---|---|---|
| iOS, macOS | Apple Vision | Those the OS reports | None |
| Windows | `Windows.Media.Ocr` | Those with a recognizer on the system | None |
| Android | ML Kit text recognition v2 | Latin, Chinese, Devanagari, Japanese, Korean | ML Kit and a Java class in your app |
| Linux | ocrs | Latin only | Load two model files |
| Web | ocrs | Latin only | Load two model files |
| Others | none | none | `ERR_OCR_NOT_AVAILABLE` |

CI builds these, and does not run the Apple, Android or Windows engines. On Linux it only checks that a demo recognition finishes, not the text it returns.

## Limits

- `cancel`, `close` and timeouts answer your call but do not stop the engine. A late result is dropped.
- The platform recognizer is shared across the app. In Rust, `cancel` ends all pending calls. In TSX, it does that only when the `TextRecognizer` you call it on has a pending call. After `close` every later recognition fails with `ERR_OCR_CLOSED`.
- Results differ by engine. See [what each engine fills in](/ocr/latest/docs/guides/recognizing-text/).

## Next

- [Recognizing text](/ocr/latest/docs/guides/recognizing-text/)
- [Platform setup](/ocr/latest/docs/guides/platform-setup/)
- [API reference](/ocr/latest/docs/api/rust-and-tsx/)
