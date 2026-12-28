use std::{
    io::Cursor,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
};

use image::{
    DynamicImage, ImageBuffer, ImageDecoder, ImageReader, Pixel, Rgba, imageops,
    metadata::Orientation,
};
use ocrs::{
    ImageSource, OcrEngine, OcrEngineParams, TextChar, TextItem, TextLine as OcrsTextLine, TextWord,
};
use rten_imageproc::RotatedRect;

use crate::backend::{Backend, BackendFuture, CancelCall, RecognitionDone};
use crate::error::{ErrorKind, OcrError};
use crate::geometry::{Baseline, Span, fitted, rect_corners, union};
use crate::input::ImageInput;
use crate::language::ocrs_reads;
use crate::options::RecognitionOptions;
use crate::platform::Stop;
use crate::text::{Point, RecognizedText, Rect, TextBlock, TextElement, TextLine, TextSymbol};

// why: ocrs pads word boxes by 3 px and drops regions under 100 px² of its input, so huge pictures lose letter edges.
const LONGEST_SIDE: u32 = 2400;

const MAX_DECODED_BYTES: u64 = 512 * 1024 * 1024;

static LANGUAGES: LazyLock<Vec<String>> = LazyLock::new(|| vec!["en".to_string()]);

static ENGINE: Mutex<Option<Arc<OcrEngine>>> = Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
const LINES_PER_STEP: usize = 16;

// why: the browser cannot paint or deliver events while a step runs on its main thread.
#[cfg(target_arch = "wasm32")]
const LINES_PER_STEP: usize = 4;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn model_not_loaded() -> OcrError {
    OcrError::new(ErrorKind::ModelNotLoaded)
}

fn invalid_image() -> OcrError {
    OcrError::new(ErrorKind::InvalidImage)
}

fn engine_failure() -> OcrError {
    OcrError::new(ErrorKind::Backend)
}

impl From<ocrs::OcrError> for OcrError {
    fn from(_: ocrs::OcrError) -> Self {
        engine_failure()
    }
}

fn parse_model(bytes: Vec<u8>) -> Result<rten::Model, OcrError> {
    rten::Model::load(bytes).map_err(|_| model_not_loaded())
}

fn build_engine(detection: Vec<u8>, recognition: Vec<u8>) -> Result<Arc<OcrEngine>, OcrError> {
    OcrEngine::new(OcrEngineParams {
        detection_model: Some(parse_model(detection)?),
        recognition_model: Some(parse_model(recognition)?),
        ..OcrEngineParams::default()
    })
    .map(Arc::new)
    .map_err(|_| model_not_loaded())
}

fn refuse_unreadable(options: &RecognitionOptions) -> Result<(), OcrError> {
    if !ocrs_reads(options) {
        return Err(OcrError::new(ErrorKind::UnsupportedLanguage));
    }
    Ok(())
}

pub struct OcrsBackend {
    engine: Arc<OcrEngine>,
}

impl std::fmt::Debug for OcrsBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OcrsBackend")
    }
}

impl OcrsBackend {
    pub fn from_model_bytes(detection: Vec<u8>, recognition: Vec<u8>) -> Result<Self, OcrError> {
        Ok(Self {
            engine: build_engine(detection, recognition)?,
        })
    }
}

impl Backend for OcrsBackend {
    fn supported_languages(&self) -> BackendFuture<'_, Result<Vec<String>, OcrError>> {
        Box::pin(async { Ok(LANGUAGES.clone()) })
    }

    fn start_recognition(
        &self,
        image: &ImageInput,
        options: &RecognitionOptions,
        done: RecognitionDone,
    ) -> Result<(), OcrError> {
        self.start_cancellable(image, options, done).map(drop)
    }

    fn start_cancellable(
        &self,
        image: &ImageInput,
        options: &RecognitionOptions,
        done: RecognitionDone,
    ) -> Result<Option<CancelCall>, OcrError> {
        refuse_unreadable(options)?;
        deliver(Arc::clone(&self.engine), image.clone(), options, done).map(Some)
    }

    fn cancel_recognition(&self) {}
}

pub fn use_ocrs_models(detection: Vec<u8>, recognition: Vec<u8>) -> Result<(), OcrError> {
    let engine = build_engine(detection, recognition)?;
    *lock(&ENGINE) = Some(engine);
    Ok(())
}

#[derive(Default)]
pub(crate) struct NativeBackend;

impl NativeBackend {
    pub(crate) fn new() -> Self {
        Self
    }

    #[allow(clippy::unused_self)]
    fn engine(&self) -> Result<Arc<OcrEngine>, OcrError> {
        lock(&ENGINE).clone().ok_or_else(model_not_loaded)
    }
}

impl Backend for NativeBackend {
    fn supported_languages(&self) -> BackendFuture<'_, Result<Vec<String>, OcrError>> {
        Box::pin(async { Ok(LANGUAGES.clone()) })
    }

    fn start_recognition(
        &self,
        image: &ImageInput,
        options: &RecognitionOptions,
        done: RecognitionDone,
    ) -> Result<(), OcrError> {
        self.start_cancellable(image, options, done).map(drop)
    }

    fn start_cancellable(
        &self,
        image: &ImageInput,
        options: &RecognitionOptions,
        done: RecognitionDone,
    ) -> Result<Option<CancelCall>, OcrError> {
        refuse_unreadable(options)?;
        deliver(self.engine()?, image.clone(), options, done).map(Some)
    }

    fn cancel_recognition(&self) {}
}

#[cfg(not(target_arch = "wasm32"))]
fn deliver(
    engine: Arc<OcrEngine>,
    image: ImageInput,
    _options: &RecognitionOptions,
    done: RecognitionDone,
) -> Result<CancelCall, OcrError> {
    crate::platform::run_bounded(
        move |stop| complete(run_recognition(&engine, &image, stop, None)),
        done,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn complete<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn deliver(
    engine: Arc<OcrEngine>,
    image: ImageInput,
    options: &RecognitionOptions,
    done: RecognitionDone,
) -> Result<CancelCall, OcrError> {
    let stop = Stop::default();
    let canceller = stop.canceller();
    let deadline = options.timeout_ms.map(|limit| now_ms() + limit as f64);
    wasm_bindgen_futures::spawn_local(async move {
        done(run_recognition(&engine, &image, &stop, deadline).await);
    });
    Ok(canceller)
}

#[cfg(not(target_arch = "wasm32"))]
async fn pause() {}

#[cfg(target_arch = "wasm32")]
async fn pause() {
    use wasm_bindgen::{JsCast, JsValue};

    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let global = js_sys::global();
        let scheduled = js_sys::Reflect::get(&global, &JsValue::from_str("setTimeout"))
            .and_then(|timer| timer.dyn_into::<js_sys::Function>())
            .and_then(|timer| timer.call2(&global, &resolve, &JsValue::from_f64(0.0)));
        if scheduled.is_err() {
            let _ = resolve.call0(&JsValue::UNDEFINED);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

#[cfg(target_arch = "wasm32")]
fn now_ms() -> f64 {
    js_sys::Date::now()
}

#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

async fn checkpoint(stop: &Stop, deadline: Option<f64>) -> Result<(), OcrError> {
    pause().await;
    if stop.is_stopped() {
        return Err(OcrError::new(ErrorKind::Cancelled));
    }
    if deadline.is_some_and(|deadline| now_ms() >= deadline) {
        return Err(OcrError::new(ErrorKind::Timeout));
    }
    Ok(())
}

async fn run_recognition(
    engine: &OcrEngine,
    image: &ImageInput,
    stop: &Stop,
    deadline: Option<f64>,
) -> Result<RecognizedText, OcrError> {
    checkpoint(stop, deadline).await?;
    let Prepared { input, enlarge } = prepare_input(engine, image)?;
    checkpoint(stop, deadline).await?;
    let words = engine.detect_words(&input)?;
    checkpoint(stop, deadline).await?;
    let line_rects = engine.find_text_lines(&input, &words);
    let mut lines = Vec::with_capacity(line_rects.len());
    for step in line_rects.chunks(LINES_PER_STEP) {
        checkpoint(stop, deadline).await?;
        let recognized = engine.recognize_text(&input, step)?;
        lines.extend(
            step.iter()
                .zip(recognized)
                .filter_map(|(words, line)| Some(map_line(words, &line?)))
                .map(|line| in_input_pixels(line, enlarge)),
        );
    }
    let text = lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(build_recognized_text(lines, text))
}

struct Prepared {
    input: ocrs::OcrInput,
    enlarge: (f64, f64),
}

fn prepare_input(engine: &OcrEngine, image: &ImageInput) -> Result<Prepared, OcrError> {
    match image {
        ImageInput::Encoded(bytes) => prepare_pixels(engine, &decode_encoded(bytes)?),
        ImageInput::Rgba {
            width,
            height,
            data,
        } => {
            let pixels = ImageBuffer::<Rgba<u8>, _>::from_raw(*width, *height, data.as_slice())
                .ok_or_else(invalid_image)?;
            prepare_pixels(engine, &pixels)
        }
    }
}

fn prepare_pixels<P, C>(
    engine: &OcrEngine,
    pixels: &ImageBuffer<P, C>,
) -> Result<Prepared, OcrError>
where
    P: Pixel<Subpixel = u8> + 'static,
    C: std::ops::Deref<Target = [u8]>,
{
    let (width, height) = pixels.dimensions();
    let smaller = fitted(width, height, LONGEST_SIDE)
        .map(|(width, height)| imageops::thumbnail(pixels, width, height));
    let (data, size): (&[u8], (u32, u32)) = match &smaller {
        Some(smaller) => (smaller, smaller.dimensions()),
        None => (pixels, (width, height)),
    };
    let source = ImageSource::from_bytes(data, size).map_err(|_| invalid_image())?;
    Ok(Prepared {
        input: engine.prepare_input(source)?,
        enlarge: (
            f64::from(width) / f64::from(size.0),
            f64::from(height) / f64::from(size.1),
        ),
    })
}

fn in_input_pixels(mut line: TextLine, enlarge: (f64, f64)) -> TextLine {
    enlarge_box(&mut line.bounding_box, &mut line.corner_points, enlarge);
    for element in &mut line.elements {
        enlarge_box(
            &mut element.bounding_box,
            &mut element.corner_points,
            enlarge,
        );
        for symbol in &mut element.symbols {
            enlarge_box(&mut symbol.bounding_box, &mut symbol.corner_points, enlarge);
        }
    }
    line
}

fn enlarge_box(rect: &mut Rect, corners: &mut [Point], (x, y): (f64, f64)) {
    let times = |value: i32, by: f64| (f64::from(value) * by).round() as i32;
    *rect = Rect {
        left: times(rect.left, x),
        top: times(rect.top, y),
        right: times(rect.right, x),
        bottom: times(rect.bottom, y),
    };
    for corner in corners {
        *corner = Point {
            x: times(corner.x, x),
            y: times(corner.y, y),
        };
    }
}

fn decode_encoded(bytes: &[u8]) -> Result<image::RgbImage, OcrError> {
    decode_within(bytes, MAX_DECODED_BYTES)
}

fn decode_within(bytes: &[u8], max_bytes: u64) -> Result<image::RgbImage, OcrError> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| invalid_image())?
        .into_decoder()
        .map_err(|_| invalid_image())?;
    if decoder.total_bytes() > max_bytes {
        return Err(invalid_image());
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut decoded = DynamicImage::from_decoder(decoder).map_err(|_| invalid_image())?;
    decoded.apply_orientation(orientation);
    Ok(decoded.into_rgb8())
}

fn baseline_of(words: &[RotatedRect]) -> Baseline {
    let (x, y) = words.iter().fold((0.0, 0.0), |(x, y), word| {
        let up = word.up_axis();
        let (across_x, across_y) = (-up.y, up.x);
        let (dx, dy, length) = if across_x.abs() >= up.x.abs() {
            (across_x, across_y, word.width())
        } else {
            (up.x, up.y, word.height())
        };
        let weight = if dx < 0.0 { -length } else { length };
        (x + dx * weight, y + dy * weight)
    });
    Baseline::towards(x, y)
}

fn map_line(words: &[RotatedRect], line: &OcrsTextLine) -> TextLine {
    let baseline = baseline_of(words);
    let corners: Vec<(f32, f32)> = words
        .iter()
        .flat_map(|word| word.corners())
        .map(|point| (point.x, point.y))
        .collect();
    let along = Span::of(corners.iter().map(|&(x, y)| baseline.along(x, y)));
    let across = Span::of(corners.iter().map(|&(x, y)| baseline.across(x, y)));
    let elements: Vec<TextElement> = line
        .words()
        .map(|word| map_word(&word, baseline, across))
        .collect();
    let bounding_box =
        union(elements.iter().map(|element| &element.bounding_box)).unwrap_or_else(|| {
            let chars = line.bounding_rect();
            map_rect(chars.top(), chars.left(), chars.bottom(), chars.right())
        });
    let corner_points = match (along, across) {
        (Some(along), Some(across)) => baseline.quad(along, across),
        _ => rect_corners(&bounding_box),
    };
    TextLine {
        text: line.to_string(),
        elements,
        bounding_box,
        languages: LANGUAGES.clone(),
        corner_points,
        confidence: None,
        angle: Some(baseline.angle()),
    }
}

fn map_word(word: &TextWord<'_>, baseline: Baseline, across: Option<Span>) -> TextElement {
    let rect = word.bounding_rect();
    let bounding_box = map_rect(rect.top(), rect.left(), rect.bottom(), rect.right());
    let along = Span::of(word.chars().iter().flat_map(|character| {
        let rect = character.rect;
        let x = (rect.left() + rect.right()) as f32 / 2.0;
        let y = (rect.top() + rect.bottom()) as f32 / 2.0;
        let half = (rect.right() - rect.left()) as f32 / 2.0;
        let center = baseline.along(x, y);
        [center - half, center + half]
    }));
    let corner_points = match (along, across) {
        (Some(along), Some(across)) => baseline.quad(along, across),
        _ => rect_corners(&bounding_box),
    };
    TextElement {
        text: word.to_string(),
        symbols: word.chars().iter().map(map_char).collect(),
        bounding_box,
        languages: LANGUAGES.clone(),
        corner_points,
        confidence: None,
        angle: Some(baseline.angle()),
    }
}

fn map_char(character: &TextChar) -> TextSymbol {
    let bounding_box = map_rect(
        character.rect.top(),
        character.rect.left(),
        character.rect.bottom(),
        character.rect.right(),
    );
    TextSymbol {
        text: character.char.to_string(),
        bounding_box,
        languages: LANGUAGES.clone(),
        corner_points: rect_corners(&bounding_box),
        confidence: None,
        angle: None,
    }
}

fn map_rect(top: i32, left: i32, bottom: i32, right: i32) -> Rect {
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

fn build_recognized_text(lines: Vec<TextLine>, text: String) -> RecognizedText {
    let Some(bounding_box) = union(lines.iter().map(|line| &line.bounding_box)) else {
        return RecognizedText {
            text,
            blocks: Vec::new(),
        };
    };
    RecognizedText {
        text: text.clone(),
        blocks: vec![TextBlock {
            text,
            lines,
            bounding_box,
            languages: LANGUAGES.clone(),
            corner_points: rect_corners(&bounding_box),
        }],
    }
}
#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use super::{
        ENGINE, LANGUAGES, NativeBackend, OcrsBackend, build_recognized_text, decode_encoded,
        decode_within, in_input_pixels, lock, map_rect, use_ocrs_models,
    };
    use crate::backend::{Backend, RecognitionDone};
    use crate::error::ErrorKind;
    use crate::input::ImageInput;
    use crate::options::{RecognitionOptions, Script};
    use crate::text::{Point, Rect, TextElement, TextLine};

    static SHARED_ENGINE: Mutex<()> = Mutex::new(());

    const ROTATED: &[u8] = include_bytes!("../../tests/fixtures/hello-ocr-exif6.jpg");

    const TINY_PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2,
        0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 15, 73, 68, 65, 84, 120, 218, 99, 248, 207, 192, 192,
        240, 159, 1, 0, 7, 255, 1, 255, 184, 4, 53, 224, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
        130,
    ];

    fn rgba() -> ImageInput {
        ImageInput::Rgba {
            width: 1,
            height: 1,
            data: vec![0, 0, 0, 255],
        }
    }

    fn options(script: Script) -> RecognitionOptions {
        RecognitionOptions {
            script,
            ..RecognitionOptions::default()
        }
    }

    fn tracking_done() -> (RecognitionDone, Arc<AtomicBool>) {
        let fired = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&fired);
        (Box::new(move |_| flag.store(true, Ordering::SeqCst)), fired)
    }

    fn corner_points(rect: &Rect) -> Vec<Point> {
        let Rect {
            left,
            top,
            right,
            bottom,
        } = *rect;
        vec![
            Point { x: left, y: top },
            Point { x: right, y: top },
            Point {
                x: right,
                y: bottom,
            },
            Point { x: left, y: bottom },
        ]
    }

    fn element(text: &str, bounding_box: Rect) -> TextElement {
        TextElement {
            text: text.to_string(),
            symbols: Vec::new(),
            languages: LANGUAGES.clone(),
            corner_points: corner_points(&bounding_box),
            bounding_box,
            confidence: None,
            angle: None,
        }
    }

    fn line(text: &str, bounding_box: Rect, elements: Vec<TextElement>) -> TextLine {
        TextLine {
            text: text.to_string(),
            elements,
            languages: LANGUAGES.clone(),
            corner_points: corner_points(&bounding_box),
            bounding_box,
            confidence: None,
            angle: None,
        }
    }

    #[test]
    fn map_rect_keeps_tlbr_edges() {
        let rect = map_rect(10, 5, 30, 25);
        assert_eq!(
            rect,
            Rect {
                left: 5,
                top: 10,
                right: 25,
                bottom: 30
            }
        );
    }

    #[test]
    fn a_shrunk_picture_answers_in_the_input_s_pixels() {
        let bounds = Rect {
            left: 1,
            top: 2,
            right: 11,
            bottom: 12,
        };
        let shrunk = line("a", bounds, vec![element("a", bounds)]);
        let found = in_input_pixels(shrunk, (4.0, 3.0));
        let expected = Rect {
            left: 4,
            top: 6,
            right: 44,
            bottom: 36,
        };
        assert_eq!(found.bounding_box, expected);
        assert_eq!(found.corner_points, corner_points(&expected));
        assert_eq!(found.elements[0].bounding_box, expected);
        assert_eq!(found.elements[0].corner_points, corner_points(&expected));
    }

    #[test]
    fn build_recognized_text_groups_lines_under_one_block() {
        let first = line(
            "hello world",
            Rect {
                left: 0,
                top: 0,
                right: 40,
                bottom: 10,
            },
            vec![element(
                "hello",
                Rect {
                    left: 0,
                    top: 0,
                    right: 20,
                    bottom: 10,
                },
            )],
        );
        let second = line(
            "again",
            Rect {
                left: 2,
                top: 12,
                right: 30,
                bottom: 22,
            },
            Vec::new(),
        );
        let result = build_recognized_text(vec![first, second], "hello world\nagain".to_string());
        assert_eq!(result.text, "hello world\nagain");
        assert_eq!(result.blocks.len(), 1);
        let block = &result.blocks[0];
        assert_eq!(block.text, "hello world\nagain");
        assert_eq!(block.lines.len(), 2);
        assert_eq!(
            block.bounding_box,
            Rect {
                left: 0,
                top: 0,
                right: 40,
                bottom: 22
            }
        );
        assert_eq!(block.languages, vec!["en".to_string()]);
        assert_eq!(block.corner_points.len(), 4);
        let first_line = &block.lines[0];
        assert_eq!(first_line.elements.len(), 1);
        assert_eq!(first_line.elements[0].text, "hello");
        assert_eq!(first_line.corner_points.len(), 4);
    }

    #[test]
    fn build_recognized_text_without_lines_is_empty_success() {
        let result = build_recognized_text(Vec::new(), String::new());
        assert_eq!(result.text, "");
        assert!(result.blocks.is_empty());
    }

    #[test]
    fn decode_encoded_reads_png_bytes() {
        let decoded = decode_encoded(TINY_PNG).unwrap();
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.as_raw(), &[255, 0, 0, 0, 255, 0]);
    }

    #[test]
    fn decode_encoded_rejects_garbage_as_invalid_image() {
        let error = decode_encoded(&[1, 2, 3, 4]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidImage);
    }

    #[test]
    fn a_picture_that_decodes_past_the_memory_budget_is_refused() {
        assert_eq!(
            decode_within(TINY_PNG, 5).unwrap_err().kind(),
            ErrorKind::InvalidImage
        );
        assert!(decode_within(TINY_PNG, 6).is_ok());
    }

    #[test]
    fn decode_encoded_turns_a_photo_the_way_its_exif_orientation_says() {
        let stored = image::load_from_memory(ROTATED).unwrap();
        let shown = decode_encoded(ROTATED).unwrap();
        assert!(stored.width() < stored.height());
        assert_eq!(shown.dimensions(), (900, 260));
    }

    #[test]
    fn garbage_model_bytes_fail_with_model_not_loaded() {
        let error = OcrsBackend::from_model_bytes(b"junk".to_vec(), b"junk".to_vec()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ModelNotLoaded);
    }

    #[test]
    fn use_ocrs_models_rejects_garbage_and_stores_nothing() {
        let _engine = lock(&SHARED_ENGINE);
        *lock(&ENGINE) = None;
        let error = use_ocrs_models(b"junk".to_vec(), b"junk".to_vec()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ModelNotLoaded);
        let (done, fired) = tracking_done();
        let error = NativeBackend::new()
            .start_recognition(&rgba(), &options(Script::Latin), done)
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ModelNotLoaded);
        assert!(!fired.load(Ordering::SeqCst));
    }

    #[test]
    fn a_non_latin_script_is_refused_before_any_work_starts() {
        let (done, fired) = tracking_done();
        let error = NativeBackend::new()
            .start_recognition(&rgba(), &options(Script::Japanese), done)
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::UnsupportedLanguage);
        assert!(!fired.load(Ordering::SeqCst));
    }

    #[test]
    fn native_backend_without_models_reports_model_not_loaded() {
        let _engine = lock(&SHARED_ENGINE);
        *lock(&ENGINE) = None;
        let (done, fired) = tracking_done();
        let error = NativeBackend::new()
            .start_recognition(&rgba(), &options(Script::Latin), done)
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ModelNotLoaded);
        assert!(!fired.load(Ordering::SeqCst));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn loading_models_again_replaces_the_engine_in_use() {
        let _engine = lock(&SHARED_ENGINE);
        let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/demo/assets");
        let read = |file: &str| {
            std::fs::read(format!("{directory}/{file}"))
                .expect("run examples/demo/fetch-models.sh first")
        };
        let load = || {
            use_ocrs_models(read("text-detection.onnx"), read("text-recognition.onnx")).unwrap();
        };
        let backend = NativeBackend::new();
        load();
        let first = backend.engine().unwrap();
        load();
        let second = backend.engine().unwrap();
        assert!(
            !Arc::ptr_eq(&first, &second),
            "the old models stayed in use"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_step_past_the_deadline_times_out() {
        let stop = crate::platform::Stop::default();
        let step = |deadline| super::complete(super::checkpoint(&stop, deadline));
        assert_eq!(step(None), Ok(()));
        assert_eq!(step(Some(f64::MAX)), Ok(()));
        assert_eq!(step(Some(0.0)).unwrap_err().kind(), ErrorKind::Timeout);
        stop.stop();
        assert_eq!(step(Some(0.0)).unwrap_err().kind(), ErrorKind::Cancelled);
    }

    #[test]
    fn supported_languages_answer_english_without_models() {
        let backend = NativeBackend::new();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let languages = runtime.block_on(backend.supported_languages()).unwrap();
        assert_eq!(languages, vec!["en".to_string()]);
    }
}
