use std::ptr::null;

use objc2::{AnyThread, rc::Retained};
use objc2_core_foundation::{CFData, CFDictionary, CFNumber, CFRetained, CFString, CGPoint};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
};
use objc2_foundation::{NSArray, NSDictionary, NSRange, NSString};
use objc2_image_io::{CGImagePropertyOrientation, CGImageSource, kCGImagePropertyOrientation};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRecognizedText, VNRectangleObservation,
    VNRequest, VNRequestTextRecognitionLevel,
};

use crate::{
    backend::{Backend, BackendFuture, CancelCall, RecognitionDone},
    error::{ErrorKind, OcrError},
    geometry::{angle_of, bounding, rect_corners, union},
    input::ImageInput,
    language::{matching, requested},
    options::RecognitionOptions,
    platform::{Stop, run_bounded},
    text::{Point, RecognizedText, Rect, TextBlock, TextElement, TextLine, TextSymbol},
};

pub(crate) struct NativeBackend;

fn invalid_image() -> OcrError {
    OcrError::new(ErrorKind::InvalidImage)
}

fn backend_failure() -> OcrError {
    OcrError::new(ErrorKind::Backend)
}

fn supported_recognition_languages() -> Result<Vec<String>, OcrError> {
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    // SAFETY: the method's only contract is the error convention; no memory-safety preconditions.
    unsafe { request.supportedRecognitionLanguagesAndReturnError() }
        .map(|languages| languages.to_vec().iter().map(|l| l.to_string()).collect())
        .map_err(|error| backend_failure().with_status(error.code() as i64))
}

fn orientation_of(value: i32) -> CGImagePropertyOrientation {
    match value {
        2 => CGImagePropertyOrientation::UpMirrored,
        3 => CGImagePropertyOrientation::Down,
        4 => CGImagePropertyOrientation::DownMirrored,
        5 => CGImagePropertyOrientation::LeftMirrored,
        6 => CGImagePropertyOrientation::Right,
        7 => CGImagePropertyOrientation::RightMirrored,
        8 => CGImagePropertyOrientation::Left,
        _ => CGImagePropertyOrientation::Up,
    }
}

fn upright_size(orientation: CGImagePropertyOrientation, width: u32, height: u32) -> (u32, u32) {
    match orientation {
        CGImagePropertyOrientation::LeftMirrored
        | CGImagePropertyOrientation::Right
        | CGImagePropertyOrientation::RightMirrored
        | CGImagePropertyOrientation::Left => (height, width),
        _ => (width, height),
    }
}

fn stored_orientation(source: &CGImageSource) -> CGImagePropertyOrientation {
    // SAFETY: no options are passed, so no generic can be wrong.
    let Some(properties) = (unsafe { source.properties_at_index(0, None) }) else {
        return CGImagePropertyOrientation::Up;
    };
    // SAFETY: Image I/O keys its properties by CFString, and only the orientation, a CFNumber, is read.
    let properties =
        unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFNumber>>(properties) };
    // SAFETY: the key is a constant string that Image I/O owns.
    let key = unsafe { kCGImagePropertyOrientation };
    properties
        .get(key)
        .and_then(|value| value.as_i32())
        .map_or(CGImagePropertyOrientation::Up, orientation_of)
}

type Picture = (CFRetained<CGImage>, CGImagePropertyOrientation);

fn picture(image: &ImageInput) -> Result<Picture, OcrError> {
    match image {
        ImageInput::Encoded(bytes) => {
            let data = CFData::from_bytes(bytes);
            // SAFETY: `data` is a CFData and no options are passed, so no generic can be wrong.
            let source =
                unsafe { CGImageSource::with_data(&data, None) }.ok_or_else(invalid_image)?;
            // SAFETY: the source is a live image source; count takes no options.
            if unsafe { source.count() } == 0 {
                return Err(invalid_image());
            }
            // SAFETY: index 0 exists because count() reported at least one image.
            let decoded = unsafe { source.image_at_index(0, None) }.ok_or_else(invalid_image)?;
            let orientation = stored_orientation(&source);
            Ok((decoded, orientation))
        }
        ImageInput::Rgba {
            width,
            height,
            data,
        } => {
            let bytes = CFData::from_bytes(data);
            let provider = CGDataProvider::with_cf_data(Some(&bytes)).ok_or_else(invalid_image)?;
            let space = CGColorSpace::new_device_rgb().ok_or_else(backend_failure)?;
            let bitmap = CGBitmapInfo::from_bits_retain(CGImageAlphaInfo::Last.0);
            // SAFETY: decode is null, and 8-8-8-8 with alpha last is a supported bitmap format.
            let decoded = unsafe {
                CGImage::new(
                    *width as usize,
                    *height as usize,
                    8,
                    32,
                    *width as usize * 4,
                    Some(&space),
                    bitmap,
                    Some(&provider),
                    null(),
                    true,
                    CGColorRenderingIntent::RenderingIntentDefault,
                )
            }
            .ok_or_else(backend_failure)?;
            Ok((decoded, CGImagePropertyOrientation::Up))
        }
    }
}

struct Running(Retained<VNRecognizeTextRequest>);

// SAFETY: -[VNRequest cancel] is made to be called while another thread performs the request.
unsafe impl Send for Running {}

impl Running {
    fn cancel(self) {
        // SAFETY: the request is retained, and cancel takes no arguments.
        unsafe { self.0.cancel() }
    }
}

struct Word<'a> {
    text: &'a str,
    start: usize,
    length: usize,
}

fn words(line: &str) -> impl Iterator<Item = Word<'_>> {
    let mut seen = 0;
    let mut units = 0;
    line.split_whitespace().map(move |text| {
        let at = text.as_ptr() as usize - line.as_ptr() as usize;
        units += line[seen..at].encode_utf16().count();
        let start = units;
        let length = text.encode_utf16().count();
        units += length;
        seen = at + text.len();
        Word {
            text,
            start,
            length,
        }
    })
}

struct Canvas {
    width: u32,
    height: u32,
}

struct Outline {
    bounding_box: Rect,
    corner_points: Vec<Point>,
    angle: f32,
}

impl Canvas {
    fn point(&self, point: CGPoint) -> Point {
        Point {
            x: (point.x * f64::from(self.width)).round() as i32,
            y: ((1.0 - point.y) * f64::from(self.height)).round() as i32,
        }
    }

    fn outline(&self, observation: &VNRectangleObservation) -> Outline {
        // SAFETY: the observation is a live rectangle observation; the getters are plain.
        let corner_points = unsafe {
            [
                observation.topLeft(),
                observation.topRight(),
                observation.bottomRight(),
                observation.bottomLeft(),
            ]
        }
        .map(|point| self.point(point));
        let [top_left, top_right, ..] = corner_points;
        let corner_points = corner_points.to_vec();
        Outline {
            bounding_box: bounding(&corner_points),
            angle: angle_of(
                (top_right.x - top_left.x) as f32,
                (top_right.y - top_left.y) as f32,
            ),
            corner_points,
        }
    }

    fn range(&self, text: &VNRecognizedText, start: usize, length: usize) -> Option<Outline> {
        // SAFETY: the range lies inside the candidate's own string.
        let observation =
            unsafe { text.boundingBoxForRange_error(NSRange::new(start, length)) }.ok()?;
        Some(self.outline(&observation))
    }

    fn element(
        &self,
        text: &VNRecognizedText,
        word: &Word<'_>,
        languages: &[String],
    ) -> Option<TextElement> {
        let outline = self.range(text, word.start, word.length)?;
        let mut start = word.start;
        let mut symbols = Vec::new();
        for character in word.text.chars() {
            let length = character.len_utf16();
            if let Some(symbol) = self.range(text, start, length) {
                symbols.push(TextSymbol {
                    text: character.to_string(),
                    bounding_box: symbol.bounding_box,
                    languages: languages.to_vec(),
                    corner_points: symbol.corner_points,
                    confidence: None,
                    angle: Some(symbol.angle),
                });
            }
            start += length;
        }
        // why: Vision can answer every range inside a word with the box of the whole word.
        if symbols.len() > 1
            && symbols
                .iter()
                .all(|symbol| symbol.bounding_box == outline.bounding_box)
        {
            symbols.clear();
        }
        Some(TextElement {
            text: word.text.to_owned(),
            symbols,
            bounding_box: outline.bounding_box,
            languages: languages.to_vec(),
            corner_points: outline.corner_points,
            confidence: None,
            angle: Some(outline.angle),
        })
    }
}

fn recognize(
    image: &ImageInput,
    wanted: &[String],
    stop: &Stop,
) -> Result<RecognizedText, OcrError> {
    let supported = supported_recognition_languages()?;
    let languages = wanted
        .iter()
        .map(|tag| {
            matching(&supported, tag)
                .cloned()
                .ok_or_else(|| OcrError::new(ErrorKind::UnsupportedLanguage))
        })
        .collect::<Result<Vec<String>, OcrError>>()?;
    let (cg, orientation) = picture(image)?;
    let (width, height) = upright_size(
        orientation,
        CGImage::width(Some(&cg)) as u32,
        CGImage::height(Some(&cg)) as u32,
    );
    let canvas = Canvas { width, height };
    let options = NSDictionary::new();
    // SAFETY: the options dictionary is empty, so its generics cannot be wrong.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_orientation_options(
            VNImageRequestHandler::alloc(),
            &cg,
            orientation,
            &options,
        )
    };
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    let names: Vec<Retained<NSString>> = languages
        .iter()
        .map(|language| NSString::from_str(language))
        .collect();
    request.setRecognitionLanguages(&NSArray::from_retained_slice(&names));
    let running = Running(request.clone());
    stop.on_stop(move || running.cancel());
    if stop.is_stopped() {
        return Err(OcrError::new(ErrorKind::Cancelled));
    }
    let request_ref: &VNRequest = &request;
    let requests = NSArray::from_slice(&[request_ref]);
    handler
        .performRequests_error(&requests)
        .map_err(|error| backend_failure().with_status(error.code() as i64))?;
    let lines = request
        .results()
        .map_or_else(Vec::new, |observations| observations.to_vec())
        .iter()
        .filter_map(|observation| {
            let text = observation.topCandidates(1).firstObject()?;
            let string = text.string().to_string();
            // SAFETY: the observation is a live rectangle observation; the getter is plain.
            let area = unsafe { observation.boundingBox() };
            let outline = canvas.outline(observation);
            Some(TextLine {
                elements: words(&string)
                    .filter_map(|word| canvas.element(&text, &word, &languages))
                    .collect(),
                bounding_box: pixel_rect(
                    area.origin.x,
                    area.origin.y,
                    area.size.width,
                    area.size.height,
                    width,
                    height,
                ),
                languages: languages.clone(),
                corner_points: outline.corner_points,
                confidence: Some(text.confidence()),
                angle: Some(outline.angle),
                text: string,
            })
        })
        .collect();
    Ok(one_block(lines, languages))
}

fn pixel_rect(x: f64, y: f64, w: f64, h: f64, width: u32, height: u32) -> Rect {
    Rect {
        left: (x * f64::from(width)).round() as i32,
        top: ((1.0 - y - h) * f64::from(height)).round() as i32,
        right: ((x + w) * f64::from(width)).round() as i32,
        bottom: ((1.0 - y) * f64::from(height)).round() as i32,
    }
}

fn joined_text(texts: &[&str]) -> String {
    texts.join("\n")
}

fn one_block(lines: Vec<TextLine>, languages: Vec<String>) -> RecognizedText {
    let Some(bounding_box) = union(lines.iter().map(|line| &line.bounding_box)) else {
        return RecognizedText {
            text: String::new(),
            blocks: Vec::new(),
        };
    };
    let text = joined_text(
        &lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>(),
    );
    RecognizedText {
        text: text.clone(),
        blocks: vec![TextBlock {
            text,
            lines,
            bounding_box,
            languages,
            corner_points: rect_corners(&bounding_box),
        }],
    }
}

impl Backend for NativeBackend {
    fn supported_languages(&self) -> BackendFuture<'_, Result<Vec<String>, OcrError>> {
        Box::pin(async {
            nsh_core::prelude::blocking(supported_recognition_languages)
                .await
                .map_err(|_| backend_failure())?
        })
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
        let image = image.clone();
        let wanted = requested(options);
        run_bounded(move |stop| recognize(&image, &wanted, stop), done).map(Some)
    }

    fn cancel_recognition(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normalized_box_maps_to_a_top_left_pixel_rect() {
        let rect = pixel_rect(0.1, 0.25, 0.5, 0.5, 100, 200);
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (10, 50, 60, 150)
        );
    }

    #[test]
    fn the_full_image_covers_every_pixel() {
        let rect = pixel_rect(0.0, 0.0, 1.0, 1.0, 100, 200);
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (0, 0, 100, 200)
        );
    }

    #[test]
    fn words_are_counted_in_utf_16_units() {
        let found: Vec<(&str, usize, usize)> = words(" 𝄞a  bc ")
            .map(|word| (word.text, word.start, word.length))
            .collect();
        assert_eq!(found, [("𝄞a", 1, 3), ("bc", 6, 2)]);
        assert_eq!(words("").count(), 0);
    }

    #[test]
    fn a_sideways_photo_swaps_width_and_height() {
        for value in 1..=4 {
            assert_eq!(upright_size(orientation_of(value), 30, 20), (30, 20));
        }
        for value in 5..=8 {
            assert_eq!(upright_size(orientation_of(value), 30, 20), (20, 30));
        }
        assert_eq!(orientation_of(0), CGImagePropertyOrientation::Up);
    }

    #[test]
    fn edges_round_to_the_nearest_pixel() {
        let rect = pixel_rect(0.125, 0.0, 0.5, 0.25, 100, 100);
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (13, 75, 63, 100)
        );
    }

    #[test]
    fn the_joined_text_separates_lines_with_newlines() {
        assert_eq!(joined_text(&["alpha", "beta"]), "alpha\nbeta");
        assert_eq!(joined_text(&[]), "");
    }

    fn line(text: &str, left: i32, top: i32, right: i32, bottom: i32) -> TextLine {
        let bounding_box = Rect {
            left,
            top,
            right,
            bottom,
        };
        TextLine {
            text: text.to_owned(),
            elements: Vec::new(),
            bounding_box,
            languages: vec!["en-US".to_owned()],
            corner_points: rect_corners(&bounding_box),
            confidence: Some(0.5),
            angle: None,
        }
    }

    #[test]
    fn one_block_groups_the_lines_and_covers_them() {
        let lines = vec![line("alpha", 0, 0, 10, 10), line("beta", 5, 5, 20, 30)];
        let recognized = one_block(lines, vec!["en-US".to_owned()]);
        assert_eq!(recognized.text, "alpha\nbeta");
        let block = &recognized.blocks[0];
        assert_eq!(block.text, "alpha\nbeta");
        assert_eq!(block.languages, vec!["en-US".to_owned()]);
        assert_eq!(
            (
                block.bounding_box.left,
                block.bounding_box.top,
                block.bounding_box.right,
                block.bounding_box.bottom
            ),
            (0, 0, 20, 30)
        );
        assert_eq!(block.lines.len(), 2);
        assert_eq!(block.corner_points.len(), 4);
    }

    #[test]
    fn no_lines_mean_no_blocks_and_empty_text() {
        let recognized = one_block(Vec::new(), vec!["en-US".to_owned()]);
        assert_eq!(recognized.text, "");
        assert!(recognized.blocks.is_empty());
    }
}
