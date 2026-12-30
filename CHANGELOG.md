# Changelog

## [0.6.1] - 2026-12-30

- Require NSH 0.12.0.

## [0.6.0] - 2026-12-28

- New: a `languages` option in Rust and TSX, `file://` paths, and `content://` and `android.resource://` on Android.
- New: `Backend::start_cancellable` cancels one call, and `useOcrsModels` works on Android.
- Android: ML Kit is loaded through the app's class loader. An app without ML Kit reads Latin text with ocrs, using the models passed to `useOcrsModels`, as on Linux and web. ML Kit is not part of this crate: the app has to bundle it.
- Android: `supportedLanguages` lists what the app can read, and a language that no ML Kit model reads is refused with `ERR_OCR_UNSUPPORTED_LANGUAGE`.
- Closing or cancelling one recognizer no longer affects others. Vision, Windows and ML Kit are told to stop on cancel and timeout.
- EXIF orientation is applied on every platform.
- Windows: images over the engine's size limit are scaled down and boxes scaled back. `angle` and rotated corners follow the text, and Latin falls back to an installed recognizer.
- Apple: words, symbols, real corners and the angle are returned.
- Linux and web: `cornerPoints` are four rotated corners and `angle` is set. Loading models again replaces the old ones.
- ocrs (Linux, web, Android without ML Kit) shrinks pictures over 2400 px on the longest side before reading. Boxes stay in the input's pixels.
- Web: ocrs yields between steps, so cancel and timeouts act between them. Text detection and model parsing still block the page's thread.
- TSX: a fractional `timeoutMs` is rounded up, a non-finite one is refused, and errors carry the platform `status`.
- The macOS job's commands passed locally on 2026-12-28 while GitHub's macOS runners were busy.

## [0.5.0] - 2026-12-27

- Require NSH 0.11.1.

## [0.4.0] - 2026-12-24

- Require NSH 0.11.0.

## [0.3.0] - 2026-12-19

- Require NSH 0.10.1.

## [0.2.0] - 2026-12-09

- Require NSH 0.9.
- CI run [48379110290](https://github.com/SuperNSH/ocr/actions/runs/48379110290) passed every Linux, Windows, Android and web job; with GitHub's macOS runners unavailable, the macOS and iOS jobs' commands passed locally on 2026-12-09.

## [0.1.0] - 2026-11-24

- First release on crates.io.
