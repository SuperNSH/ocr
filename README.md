# nsh-ocr

Recognise text in images for [Native Shell](https://nsh.dev) apps, in Rust and in TSX. The native engines are Apple Vision, Android ML Kit, `Windows.Media.Ocr`, and [ocrs](https://github.com/robertknight/ocrs) on Linux and the web. The names follow Flutter's [`google_mlkit_text_recognition`](https://pub.dev/packages/google_mlkit_text_recognition) and the React Native module [`react-native-mlkit-text-recognition`](https://www.npmjs.com/package/@infinitered/react-native-mlkit-text-recognition), so an app that knows either knows this one.

What it does:

- Runs recognition on the platform's own engine: Vision on iOS and macOS, ML Kit text recognition v2 on Android, `Windows.Media.Ocr` on Windows, and ocrs on Linux and the web.
- Takes an image as encoded bytes (PNG or JPEG), raw RGBA pixels, or a file path in the TSX layer.
- Returns the full text and the `RecognizedText` → `TextBlock` → `TextLine` → `TextElement` → `TextSymbol` tree, with bounding boxes, corner points, languages, and the confidence and angle each platform can give.
- Reports failures with stable codes such as `ERR_OCR_INVALID_IMAGE`, `ERR_OCR_UNSUPPORTED_LANGUAGE` or `ERR_OCR_MODEL_NOT_LOADED`.
- Resolves every call exactly once, including on cancel, close and timeout.

`docs/parity.md` maps every reference API to its Rust and TSX counterpart. `docs/decisions.md` says why each choice was made.

## Install

In the app's directory:

```sh
nsh add nsh-ocr
```

Needs NSH 0.11.0 or later.

The TSX imports are `nsh-ocr`, `nsh-ocr/rust` and `nsh-ocr/memory`.

## Try the demo

The demo in `examples/demo` shows the engine's supported languages, loads the ocrs model files on Linux and the web, and recognises a rendered HELLO OCR bitmap. Open it on the web at https://supernsh.github.io/ocr/ (the web runs ocrs with the bundled models, so recognition there is real), or download a build of the latest `master`:

| Platform | Download |
|---|---|
| macOS (Apple silicon) | [ocr-demo-macos-arm64.zip](https://github.com/SuperNSH/ocr/releases/latest/download/ocr-demo-macos-arm64.zip) |
| macOS (Intel) | [ocr-demo-macos-x86_64.zip](https://github.com/SuperNSH/ocr/releases/latest/download/ocr-demo-macos-x86_64.zip) |
| Linux x86_64 | [ocr-demo-linux-x86_64.tar.gz](https://github.com/SuperNSH/ocr/releases/latest/download/ocr-demo-linux-x86_64.tar.gz) |
| Linux arm64 | [ocr-demo-linux-arm64.tar.gz](https://github.com/SuperNSH/ocr/releases/latest/download/ocr-demo-linux-arm64.tar.gz) |
| Windows x86_64 | [ocr-demo-windows-x86_64.zip](https://github.com/SuperNSH/ocr/releases/latest/download/ocr-demo-windows-x86_64.zip) |
| Windows arm64 | [ocr-demo-windows-arm64.zip](https://github.com/SuperNSH/ocr/releases/latest/download/ocr-demo-windows-arm64.zip) |
| iOS simulator | [ocr-demo-ios-simulator.zip](https://github.com/SuperNSH/ocr/releases/latest/download/ocr-demo-ios-simulator.zip) |
| Android (arm64) | [ocr-demo-android.apk](https://github.com/SuperNSH/ocr/releases/latest/download/ocr-demo-android.apk) |
| Web (static site) | [ocr-demo-web.tar.gz](https://github.com/SuperNSH/ocr/releases/latest/download/ocr-demo-web.tar.gz) |

- **macOS:** the app is signed ad hoc, not notarized, and needs macOS 14 or later. macOS quarantines what a browser downloads, so clear that before opening it: `xattr -dr com.apple.quarantine <the unzipped .app>`.
- **iOS simulator:** an arm64 simulator build, so it needs Xcode with an iOS simulator runtime on an Apple silicon Mac. Unzip it and install it on a booted simulator with `xcrun simctl install booted <the unzipped .app>`, or drag the `.app` onto the simulator window.
- **Android:** the APK carries ML Kit's Latin recognizer only. The other four scripts' recognizers are not bundled, so calls for them fail with `ERR_OCR_BACKEND` on the device.

## Install and use it in Rust

Add the crate to `Cargo.toml`:

```toml
[dependencies]
nsh-ocr = "0.4"
```

```rust
use nsh_ocr::{ImageInput, RecognitionOptions, TextRecognizer};

async fn read_text(recognizer: &TextRecognizer, png: Vec<u8>) -> Result<String, nsh_ocr::OcrError> {
    let image = ImageInput::Encoded(png);
    let options = RecognitionOptions::default();
    let text = recognizer.process_image(&image, &options).await?;
    Ok(text.text)
}
```

Match on `error.code()` for the cases an app handles, such as `ERR_OCR_UNSUPPORTED_LANGUAGE` or `ERR_OCR_MODEL_NOT_LOADED`. `TextRecognizer::with_backend` takes any `Backend`, including the `FakeBackend` the tests use.

On Linux and the web, ocrs needs the two model files before it can recognise anything. Load them once with `use_ocrs_models(detection, recognition)`; without them every call is `ERR_OCR_MODEL_NOT_LOADED`. Apple, Android and Windows use the platform's own models and need nothing.

## Install and use it in TSX

After `nsh add nsh-ocr`, import as below. From a local checkout instead, add a path dependency in the app's `nsh.json`:

```json
{
  "name": "My app",
  "id": "com.example.app",
  "version": "0.1.0",
  "build": 1,
  "entry": "App.tsx",
  "dependencies": {
    "nsh-ocr": { "path": "path/to/ocr" }
  }
}
```

```tsx
import { OcrError, TextRecognizer, rustBackend } from "nsh-ocr";

const recognizer = new TextRecognizer({ backend: rustBackend() });

const text = await recognizer.processImage({ path: "/tmp/receipt.png" }, { script: "latin" });
console.log(text.text);
```

On Linux and the web, load the models before the first call:

```tsx
import { useOcrsModels } from "nsh-ocr";
import detectionUrl from "./assets/text-detection.onnx?url";
import recognitionUrl from "./assets/text-recognition.onnx?url";

const [detection, recognition] = await Promise.all([
  fetch(detectionUrl).then((response) => response.arrayBuffer()),
  fetch(recognitionUrl).then((response) => response.arrayBuffer()),
]);
await useOcrsModels(new Uint8Array(detection), new Uint8Array(recognition));
```

The demo's `examples/demo/fetch-models.sh` downloads the pinned model files; they are not tracked, because they are large.

`examples/demo` is a complete app. [Try the demo](#try-the-demo) links its builds. `examples/tsx-app` holds the TSX example and test suite, and `examples/rust-app` holds the Rust example and headless test.

## Platforms

| Platform | Engine | Status |
|---|---|---|
| iOS, macOS | Vision `VNRecognizeTextRequest`, languages queried at runtime | Builds in CI. Vision itself is not run in CI |
| Windows | `Windows.Media.Ocr`, languages queried at runtime | Builds and tests in CI |
| Android | ML Kit text recognition v2, one recognizer per script, over JNI | Builds in CI. The demo APK bundles the Latin model only |
| Linux | ocrs 0.14.0, Latin only, models supplied by the app | Builds and tests in CI |
| Web (wasm32) | ocrs 0.14.0, Latin only, models supplied by the app | Builds in CI; the demo runs recognition in the browser |
| Anything else | none | `ERR_OCR_NOT_AVAILABLE` |

Limits:

- **CI does not exercise the Apple, Android or Windows engines, or hold a camera or device.** The Rust and TSX suites drive `FakeBackend` and `memoryBackend`; the demo test on Linux runs ocrs with the fetched models but only checks that the call settles, not the recognized text. The platform bridges are compiled for their targets, and their pure mapping functions have unit tests. Recognition on the other engines is checked by hand through the demo builds, and on the web.
- **Cancel does not stop a platform engine.** `cancel()` and `close()` resolve pending calls with `ERR_OCR_CANCELLED` and ask the backend to stop; a late platform answer is dropped. A dropped call does the same.
- **A timeout frees the caller, not the engine.** `timeoutMs` resolves the call with `ERR_OCR_TIMEOUT` and the late answer is dropped.
- **Linux and web support Latin only.** ocrs' public models read Latin script; any other script is `ERR_OCR_UNSUPPORTED_LANGUAGE`.
- **The Android demo needs a Gradle shell.** ML Kit ships Android resources and the JNI callback class is Java, so `examples/demo/android` builds the shell APK and merges NSH's APK into it. Other apps that use the crate need the same ML Kit artifacts in their build.

## Layout

- `src/`: the Rust crate and native module — errors, input, options, result types, the backend trait, the recognizer core, the native class, and the platform bridges under `src/platform/`.
- `tsx/`: the TypeScript module: the same API in TSX names, a memory backend for tests, and the wrapper over the native class.
- `tests/`: Rust integration tests.
- `examples/demo/`: NSH demo app packaged for all nine targets.
- `examples/tsx-app/`: TSX example and `nsh test` suite.
- `examples/rust-app/`: Rust example and `nsh_testing::Headless` test.
- `docs/`: `brief.md`, `goals.md`, `decisions.md`, `parity.md`.

## What CI does, and what it does not

CI runs on every push to `master` and on pull requests:

- **Format**: `cargo fmt --all -- --check` for the root crate and `examples/rust-app`.
- **Rust** on Linux, macOS and Windows: Clippy with `-D warnings` over all targets and the test suite for `nsh-ocr` and `examples/rust-app`. The macOS job also runs Clippy with `--all-targets` for iOS and the iOS simulator.
- **Package**: `scripts/publish-crates.sh verify` and `scripts/check-nsh-add.sh`, which installs the packaged `.crate` into a fresh TSX app with `nsh add --path` and checks the three exports.
- **Cross-check** for Android and wasm: Clippy with `--all-targets`, which compiles each platform's code and its inline tests.
- **TypeScript**: `nsh check`, `nsh build` with no warnings, and `nsh test` in `examples/tsx-app`; the same three in `examples/demo`, with the model files fetched first.
- **Demo**, on `master` only (or manual dispatch with `demo: true`): NSH 0.11.0 is installed with its official installer, `examples/demo` is packaged for macOS, Linux and Windows (x86_64 and arm64), the iOS simulator, Android and the web, and the `latest` release is replaced with those nine builds. The Apple builds are added when their Macs finish; until then the release keeps the previous ones and says so.
- **Pages**, on `master` only: the demo's web build is deployed to GitHub Pages at https://supernsh.github.io/ocr/.

CI does **not** exercise the Apple, Android or Windows engines, hold a camera or device, or run an Android emulator or an iOS simulator. The Linux demo test runs ocrs with the fetched models, but only checks that the call settles; the bridges' runtime behavior on real hardware stays unverified there.

## Development

Nothing builds on a developer's machine. Compile, test and package in CI, and read the results with `gh run`. `cargo fmt` is the only local command the repo expects.

## License

MIT, as in [LICENSE](LICENSE).
