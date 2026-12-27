---
title: Rust & TSX API
summary: Public exports of nsh-ocr in Rust and TSX.
---

## TSX exports

From `"nsh-ocr"`:

- **Classes**: `TextRecognizer`, `OcrError`.
- **Functions**: `rustBackend`, `useOcrsModels`, `memoryBackend`, `ocrError`, `asOcrError`.
- **Constants**: `SCRIPT_LANGUAGES`, `MESSAGES`.
- **Input and options**: `ImageInput`, `RgbaImage`, `Script`, `RecognitionOptions`, `RecognizeArgs`.
- **Results**: `RecognizedText`, `TextBlock`, `TextLine`, `TextElement`, `TextSymbol`, `Rect`, `Point`.
- **Other types**: `OcrBackend`, `OcrErrorCode`, `MemoryOcr`, `MemoryOcrConfig`.

From `"nsh-ocr/rust"`: `rustBackend`, `useOcrsModels`. From `"nsh-ocr/memory"`: `memoryBackend`, `MemoryOcr`, `MemoryOcrConfig`.

| `TextRecognizer` member | Purpose |
|---|---|
| `new TextRecognizer({ backend?, script? })` | Defaults to `rustBackend()` and `latin` |
| `supportedLanguages()` | Language tags from the engine |
| `processImage(image, { script?, timeoutMs? })` | Recognize |
| `cancel()` | Resolves `true` if calls were pending |
| `close()` | Cancels and closes |

## Rust exports (`nsh_ocr`)

- **Recognizer**: `TextRecognizer` (`new`, `with_backend`, `supported_languages`, `process_image`, `cancel`, `close`).
- **Input and options**: `ImageInput`, `RecognitionOptions`, `Script`.
- **Results**: `RecognizedText`, `TextBlock`, `TextLine`, `TextElement`, `TextSymbol`, `Rect`, `Point`.
- **Backend**: `Backend`, `BackendFuture`, `RecognitionDone`, `FakeBackend`.
- **Errors**: `OcrError`, `ErrorKind`.
- **Linux and wasm32 only**: `OcrsBackend`, `use_ocrs_models`.
- **Native module**: `NativeTextRecognizer`, `NativeImageInput`, `NativeRecognitionOptions`, `NativeRecognizedText`, `NativeTextBlock`, `NativeTextLine`, `NativeTextElement`, `NativeTextSymbol`, registered as `nsh-ocr/native`.

## Error codes

| Code | Meaning |
|---|---|
| `ERR_OCR_NOT_AVAILABLE` | No engine here |
| `ERR_OCR_UNSUPPORTED_LANGUAGE` | The script is not supported |
| `ERR_OCR_MODEL_NOT_LOADED` | ocrs models missing or incompatible |
| `ERR_OCR_INVALID_IMAGE` | Empty, unreadable or wrong shape |
| `ERR_OCR_INVALID_ARGUMENT` | An argument is not allowed |
| `ERR_OCR_IO_FAILED` | The image file could not be read |
| `ERR_OCR_CLOSED` | The recognizer is closed |
| `ERR_OCR_CANCELLED` | The recognition was cancelled |
| `ERR_OCR_TIMEOUT` | The recognition timed out |
| `ERR_OCR_BACKEND` | The engine failed |

Source: [`tsx/index.ts`](https://github.com/SuperNSH/ocr/blob/master/tsx/index.ts) and [`src/lib.rs`](https://github.com/SuperNSH/ocr/blob/master/src/lib.rs).
