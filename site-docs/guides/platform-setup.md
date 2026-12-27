---
title: Platform Setup
summary: Load the ocrs models on Linux and web, and add ML Kit on Android.
---

## Linux and web: load the models

ocrs needs a text detection model and a text recognition model. The library does not ship them. Until you load them, recognition fails with `ERR_OCR_MODEL_NOT_LOADED`.

The repo's [`fetch-models.sh`](https://github.com/SuperNSH/ocr/blob/master/examples/demo/fetch-models.sh) downloads the two files the demo uses and checks their hashes. Load them once, before the first recognition. On other platforms this call fails with `ERR_OCR_NOT_AVAILABLE`, which is safe to ignore.

```tsx
import { asOcrError, useOcrsModels } from "nsh-ocr";
import detectionUrl from "./assets/text-detection.onnx?url";
import recognitionUrl from "./assets/text-recognition.onnx?url";

export async function loadModels() {
  const [detection, recognition] = await Promise.all([
    fetch(detectionUrl).then((response) => response.arrayBuffer()),
    fetch(recognitionUrl).then((response) => response.arrayBuffer()),
  ]);
  try {
    await useOcrsModels(new Uint8Array(detection), new Uint8Array(recognition));
  } catch (error: unknown) {
    if (asOcrError(error).code !== "ERR_OCR_NOT_AVAILABLE") throw error;
  }
}
```
```rust
#[cfg(any(target_os = "linux", target_arch = "wasm32"))]
pub fn load_models(detection: Vec<u8>, recognition: Vec<u8>) -> Result<(), nsh_ocr::OcrError> {
    nsh_ocr::use_ocrs_models(detection, recognition)
}
```

`use_ocrs_models` and `OcrsBackend` exist only on Linux and wasm32 builds.

## Android: ML Kit and the callback class

The crate alone is not enough on Android. Your app must include:

- The ML Kit recognizer libraries for the scripts you use. The demo adds `com.google.mlkit:text-recognition`, which covers Latin only.
- The Java class [`dev.supernsh.ocr.NativeCallback`](https://github.com/SuperNSH/ocr/blob/master/examples/demo/android/app/src/main/java/dev/supernsh/ocr/NativeCallback.java).

Without ML Kit or the class, recognition fails with `ERR_OCR_NOT_AVAILABLE`. The demo builds a Gradle app for this and merges NSH's APK into it. See [its Android folder](https://github.com/SuperNSH/ocr/blob/master/examples/demo/android/app/build.gradle).

## Apple and Windows

Nothing to add. The languages come from the system, and `supportedLanguages()` lists them.
