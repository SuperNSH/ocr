use windows::{
    Globalization::Language,
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode, SoftwareBitmap,
    },
    Media::Ocr::{OcrEngine, OcrResult},
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
    core::HSTRING,
};

use crate::{
    backend::{Backend, BackendFuture, CancelCall, RecognitionDone},
    error::{ErrorKind, OcrError},
    geometry::{bounding, rect_corners, rotate_about, union},
    input::ImageInput,
    language::{primary, requested},
    options::{RecognitionOptions, Script},
    platform::{Stop, run_bounded},
    text::{Point, RecognizedText, Rect, TextBlock, TextElement, TextLine},
};

pub(crate) struct NativeBackend;

fn backend_error<T>(result: windows::core::Result<T>) -> Result<T, OcrError> {
    result.map_err(|error| OcrError::new(ErrorKind::Backend).with_status(i64::from(error.code().0)))
}

fn image_error<T>(result: windows::core::Result<T>) -> Result<T, OcrError> {
    result.map_err(|error| {
        OcrError::new(ErrorKind::InvalidImage).with_status(i64::from(error.code().0))
    })
}

fn unsupported_language() -> OcrError {
    OcrError::new(ErrorKind::UnsupportedLanguage)
}

fn invalid_image() -> OcrError {
    OcrError::new(ErrorKind::InvalidImage)
}

struct RawLine {
    text: String,
    words: Vec<RawWord>,
}

struct RawWord {
    text: String,
    rect: Rect,
}

struct Placement {
    angle: Option<f32>,
    center: (f64, f64),
    scale: (f64, f64),
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            angle: None,
            center: (0.0, 0.0),
            scale: (1.0, 1.0),
        }
    }
}

impl Placement {
    fn corners(&self, rect: &Rect) -> Vec<Point> {
        rect_corners(rect)
            .into_iter()
            .map(|point| {
                let (x, y) = (f64::from(point.x), f64::from(point.y));
                let (x, y) = match self.angle {
                    Some(angle) => rotate_about(x, y, self.center, f64::from(angle)),
                    None => (x, y),
                };
                Point {
                    x: (x * self.scale.0).round() as i32,
                    y: (y * self.scale.1).round() as i32,
                }
            })
            .collect()
    }
}

fn signed_degrees(degrees: f64) -> f32 {
    let turned = if degrees > 180.0 {
        degrees - 360.0
    } else {
        degrees
    };
    turned as f32
}

fn rgba_to_bgra(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
        .collect()
}

fn int_rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        left: x.round() as i32,
        top: y.round() as i32,
        right: (x + width).round() as i32,
        bottom: (y + height).round() as i32,
    }
}

fn fitted(width: u32, height: u32, limit: u32) -> Option<(u32, u32)> {
    let longest = width.max(height);
    if longest <= limit {
        return None;
    }
    let shrink = |side: u32| {
        let scaled = u64::from(side) * u64::from(limit) / u64::from(longest);
        (scaled as u32).max(1)
    };
    Some((shrink(width), shrink(height)))
}

fn downscaled(rgba: &[u8], from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    let span = |at: u32, source: u32, target: u32| {
        let start = (u64::from(at) * u64::from(source) / u64::from(target)) as usize;
        let end = (u64::from(at + 1) * u64::from(source) / u64::from(target)) as usize;
        start..end.max(start + 1)
    };
    let stride = from.0 as usize * 4;
    let mut out = Vec::with_capacity(to.0 as usize * to.1 as usize * 4);
    for y in 0..to.1 {
        let rows = span(y, from.1, to.1);
        for x in 0..to.0 {
            let columns = span(x, from.0, to.0);
            let mut sum = [0u64; 4];
            for row in rows.clone() {
                let line = &rgba[row * stride + columns.start * 4..row * stride + columns.end * 4];
                for pixel in line.as_chunks::<4>().0 {
                    for (total, &channel) in sum.iter_mut().zip(pixel) {
                        *total += u64::from(channel);
                    }
                }
            }
            let count = (rows.len() * columns.len()) as u64;
            out.extend(sum.map(|total| (total / count) as u8));
        }
    }
    out
}

fn assemble_result(
    text: String,
    language: &str,
    lines: Vec<RawLine>,
    placement: &Placement,
) -> RecognizedText {
    if lines.is_empty() {
        return RecognizedText {
            text,
            blocks: Vec::new(),
        };
    }
    let block_text = lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let languages = vec![language.to_owned()];
    let mapped: Vec<TextLine> = lines
        .into_iter()
        .map(|line| {
            let covering = union(line.words.iter().map(|word| &word.rect)).unwrap_or_default();
            let corner_points = placement.corners(&covering);
            TextLine {
                text: line.text,
                elements: line
                    .words
                    .into_iter()
                    .map(|word| {
                        let corner_points = placement.corners(&word.rect);
                        TextElement {
                            text: word.text,
                            symbols: Vec::new(),
                            bounding_box: bounding(&corner_points),
                            languages: languages.clone(),
                            corner_points,
                            confidence: None,
                            angle: placement.angle,
                        }
                    })
                    .collect(),
                bounding_box: bounding(&corner_points),
                languages: languages.clone(),
                corner_points,
                confidence: None,
                angle: placement.angle,
            }
        })
        .collect();
    let block_box = union(mapped.iter().map(|line| &line.bounding_box)).unwrap_or_default();
    let block = TextBlock {
        text: block_text,
        lines: mapped,
        bounding_box: block_box,
        languages,
        corner_points: rect_corners(&block_box),
    };
    RecognizedText {
        text,
        blocks: vec![block],
    }
}

struct Installed {
    tag: String,
    script: String,
}

fn installed_languages() -> Result<Vec<Installed>, OcrError> {
    let installed = backend_error(OcrEngine::AvailableRecognizerLanguages())?;
    let mut languages = Vec::new();
    for i in 0..backend_error(installed.Size())? {
        let language = backend_error(installed.GetAt(i))?;
        languages.push(Installed {
            tag: backend_error(language.LanguageTag())?.to_string(),
            script: backend_error(language.Script())?.to_string(),
        });
    }
    Ok(languages)
}

fn recognizer_languages() -> Result<Vec<String>, OcrError> {
    Ok(installed_languages()?
        .into_iter()
        .map(|language| language.tag)
        .collect())
}

fn latin_fallback(installed: &[Installed]) -> Option<&str> {
    installed
        .iter()
        .find(|language| primary(&language.tag) == "en")
        .or_else(|| installed.iter().find(|language| language.script == "Latn"))
        .map(|language| language.tag.as_str())
}

fn engine_for_tag(tag: &str) -> Result<Option<OcrEngine>, OcrError> {
    let language = backend_error(Language::CreateLanguage(&HSTRING::from(tag)))
        .map_err(|_| unsupported_language())?;
    if !backend_error(OcrEngine::IsLanguageSupported(&language))? {
        return Ok(None);
    }
    backend_error(OcrEngine::TryCreateFromLanguage(&language)).map(Some)
}

fn engine_for(options: &RecognitionOptions) -> Result<OcrEngine, OcrError> {
    for tag in requested(options) {
        if let Some(engine) = engine_for_tag(&tag)? {
            return Ok(engine);
        }
    }
    if !options.languages.is_empty() || options.script != Script::Latin {
        return Err(unsupported_language());
    }
    let installed = installed_languages()?;
    if let Some(tag) = latin_fallback(&installed)
        && let Some(engine) = engine_for_tag(tag)?
    {
        return Ok(engine);
    }
    OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| unsupported_language())
}

struct Bitmap {
    bitmap: SoftwareBitmap,
    scale: (f64, f64),
}

fn decode_bitmap(bytes: &[u8], limit: u32) -> Result<Bitmap, OcrError> {
    let stream = backend_error(InMemoryRandomAccessStream::new())?;
    let output = backend_error(stream.GetOutputStreamAt(0))?;
    let writer = backend_error(DataWriter::CreateDataWriter(&output))?;
    backend_error(writer.WriteBytes(bytes))?;
    backend_error(backend_error(writer.StoreAsync())?.join())?;
    backend_error(writer.DetachStream())?;
    backend_error(stream.Seek(0))?;
    let operation = image_error(BitmapDecoder::CreateAsync(&stream))?;
    let decoder = image_error(operation.join())?;
    let oriented = (
        image_error(decoder.OrientedPixelWidth())?,
        image_error(decoder.OrientedPixelHeight())?,
    );
    let transform = backend_error(BitmapTransform::new())?;
    let stored = (
        image_error(decoder.PixelWidth())?,
        image_error(decoder.PixelHeight())?,
    );
    // why: BitmapTransform scales the stored pixels, before the EXIF orientation turns them.
    if let Some((width, height)) = fitted(stored.0, stored.1, limit) {
        backend_error(transform.SetScaledWidth(width))?;
        backend_error(transform.SetScaledHeight(height))?;
    }
    let operation = image_error(decoder.GetSoftwareBitmapTransformedAsync(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Premultiplied,
        &transform,
        ExifOrientationMode::RespectExifOrientation,
        ColorManagementMode::DoNotColorManage,
    ))?;
    let bitmap = image_error(operation.join())?;
    let scale = (
        f64::from(oriented.0) / f64::from(backend_error(bitmap.PixelWidth())?),
        f64::from(oriented.1) / f64::from(backend_error(bitmap.PixelHeight())?),
    );
    Ok(Bitmap { bitmap, scale })
}

fn bitmap_from_rgba(width: u32, height: u32, data: &[u8], limit: u32) -> Result<Bitmap, OcrError> {
    let smaller =
        fitted(width, height, limit).map(|size| (size, downscaled(data, (width, height), size)));
    let ((fit_width, fit_height), pixels) = match &smaller {
        Some((size, pixels)) => (*size, pixels.as_slice()),
        None => ((width, height), data),
    };
    let bitmap = backend_error(SoftwareBitmap::Create(
        BitmapPixelFormat::Bgra8,
        i32::try_from(fit_width).map_err(|_| invalid_image())?,
        i32::try_from(fit_height).map_err(|_| invalid_image())?,
    ))?;
    let stream = backend_error(InMemoryRandomAccessStream::new())?;
    let output = backend_error(stream.GetOutputStreamAt(0))?;
    let writer = backend_error(DataWriter::CreateDataWriter(&output))?;
    backend_error(writer.WriteBytes(&rgba_to_bgra(pixels)))?;
    let buffer = backend_error(writer.DetachBuffer())?;
    backend_error(SoftwareBitmap::CopyFromBuffer(&bitmap, &buffer))?;
    Ok(Bitmap {
        bitmap,
        scale: (
            f64::from(width) / f64::from(fit_width),
            f64::from(height) / f64::from(fit_height),
        ),
    })
}

fn recognize(
    image: &ImageInput,
    options: &RecognitionOptions,
    stop: &Stop,
) -> Result<RecognizedText, OcrError> {
    let engine = engine_for(options)?;
    let limit = backend_error(OcrEngine::MaxImageDimension())?;
    let Bitmap { bitmap, scale } = match image {
        ImageInput::Encoded(bytes) => decode_bitmap(bytes, limit)?,
        ImageInput::Rgba {
            width,
            height,
            data,
        } => bitmap_from_rgba(*width, *height, data, limit)?,
    };
    let operation = backend_error(engine.RecognizeAsync(&bitmap))?;
    let running = operation.clone();
    stop.on_stop(move || {
        let _ = running.Cancel();
    });
    let result = backend_error(operation.join())?;
    let engine_language = backend_error(engine.RecognizerLanguage())?;
    let tag = backend_error(engine_language.LanguageTag())?.to_string();
    let placement = Placement {
        angle: result
            .TextAngle()
            .and_then(|angle| angle.Value())
            .ok()
            .map(signed_degrees),
        center: (
            f64::from(backend_error(bitmap.PixelWidth())?) / 2.0,
            f64::from(backend_error(bitmap.PixelHeight())?) / 2.0,
        ),
        scale,
    };
    Ok(assemble_result(
        backend_error(result.Text())?.to_string(),
        &tag,
        extract_lines(&result)?,
        &placement,
    ))
}

fn extract_lines(result: &OcrResult) -> Result<Vec<RawLine>, OcrError> {
    let win_lines = backend_error(result.Lines())?;
    let mut lines = Vec::new();
    for i in 0..backend_error(win_lines.Size())? {
        let win_line = backend_error(win_lines.GetAt(i))?;
        let text = backend_error(win_line.Text())?.to_string();
        let win_words = backend_error(win_line.Words())?;
        let mut words = Vec::new();
        for j in 0..backend_error(win_words.Size())? {
            let win_word = backend_error(win_words.GetAt(j))?;
            let rect = backend_error(win_word.BoundingRect())?;
            words.push(RawWord {
                text: backend_error(win_word.Text())?.to_string(),
                rect: int_rect(rect.X, rect.Y, rect.Width, rect.Height),
            });
        }
        lines.push(RawLine { text, words });
    }
    Ok(lines)
}

impl Backend for NativeBackend {
    fn supported_languages(&self) -> BackendFuture<'_, Result<Vec<String>, OcrError>> {
        Box::pin(async {
            nsh_core::prelude::blocking(recognizer_languages)
                .await
                .map_err(|_| OcrError::new(ErrorKind::Backend))?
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
        let options = options.clone();
        run_bounded(move |stop| recognize(&image, &options, stop), done).map(Some)
    }

    fn cancel_recognition(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_to_bgra_swaps_red_and_blue_and_keeps_alpha() {
        assert_eq!(rgba_to_bgra(&[]), Vec::<u8>::new());
        assert_eq!(rgba_to_bgra(&[1, 2, 3, 4]), vec![3, 2, 1, 4]);
        assert_eq!(
            rgba_to_bgra(&[1, 2, 3, 4, 250, 100, 5, 6]),
            vec![3, 2, 1, 4, 5, 100, 250, 6]
        );
    }

    #[test]
    fn int_rect_rounds_word_boxes_to_integers() {
        assert_eq!(
            int_rect(10.4, 20.6, 5.5, 6.5),
            Rect {
                left: 10,
                top: 21,
                right: 16,
                bottom: 27
            }
        );
    }

    #[test]
    fn a_large_picture_is_fitted_inside_the_engine_limit() {
        assert_eq!(fitted(2_600, 100, 2_600), None);
        assert_eq!(fitted(10_800, 3_120, 2_600), Some((2_600, 751)));
        assert_eq!(fitted(1, 9_000, 2_600), Some((1, 2_600)));
    }

    #[test]
    fn a_downscaled_picture_averages_the_pixels_it_replaces() {
        let row = [
            0, 0, 0, 255, 100, 100, 100, 255, 200, 200, 200, 255, 60, 60, 60, 255,
        ];
        assert_eq!(
            downscaled(&row, (4, 1), (2, 1)),
            [50, 50, 50, 255, 130, 130, 130, 255]
        );
    }

    #[test]
    fn the_latin_fallback_prefers_english_then_any_latin_script() {
        let installed = |tags: &[(&str, &str)]| -> Vec<Installed> {
            tags.iter()
                .map(|&(tag, script)| Installed {
                    tag: tag.to_owned(),
                    script: script.to_owned(),
                })
                .collect()
        };
        let english = installed(&[("de-DE", "Latn"), ("en-GB", "Latn")]);
        assert_eq!(latin_fallback(&english), Some("en-GB"));
        let german = installed(&[("ja", "Jpan"), ("de-DE", "Latn")]);
        assert_eq!(latin_fallback(&german), Some("de-DE"));
        assert_eq!(latin_fallback(&installed(&[("ja", "Jpan")])), None);
    }

    #[test]
    fn words_are_turned_about_the_centre_and_scaled_to_the_input() {
        let placement = Placement {
            angle: Some(90.0),
            center: (50.0, 50.0),
            scale: (2.0, 2.0),
        };
        let rect = Rect {
            left: 60,
            top: 40,
            right: 80,
            bottom: 50,
        };
        let points: Vec<(i32, i32)> = placement
            .corners(&rect)
            .iter()
            .map(|point| (point.x, point.y))
            .collect();
        assert_eq!(points, [(120, 120), (120, 160), (100, 160), (100, 120)]);
    }

    #[test]
    fn a_reflex_text_angle_is_read_as_a_counter_clockwise_one() {
        assert_eq!(signed_degrees(8.0), 8.0);
        assert_eq!(signed_degrees(352.0), -8.0);
    }

    #[test]
    fn no_lines_map_to_no_blocks() {
        let result = assemble_result(String::new(), "en-US", Vec::new(), &Placement::default());
        assert_eq!(result.text, "");
        assert!(result.blocks.is_empty());
    }

    #[test]
    fn lines_map_without_confidence_or_angle() {
        let first = RawLine {
            text: "hello world".to_owned(),
            words: vec![
                RawWord {
                    text: "hello".to_owned(),
                    rect: Rect {
                        left: 0,
                        top: 0,
                        right: 10,
                        bottom: 8,
                    },
                },
                RawWord {
                    text: "world".to_owned(),
                    rect: Rect {
                        left: 12,
                        top: 0,
                        right: 22,
                        bottom: 8,
                    },
                },
            ],
        };
        let second = RawLine {
            text: "second".to_owned(),
            words: vec![RawWord {
                text: "second".to_owned(),
                rect: Rect {
                    left: 0,
                    top: 20,
                    right: 30,
                    bottom: 28,
                },
            }],
        };
        let result = assemble_result(
            "hello world\r\nsecond".to_owned(),
            "en-US",
            vec![first, second],
            &Placement::default(),
        );
        assert_eq!(result.blocks.len(), 1);
        let block = &result.blocks[0];
        assert_eq!(result.text, "hello world\r\nsecond");
        assert_eq!(block.text, "hello world\nsecond");
        assert_eq!(block.languages, vec!["en-US".to_owned()]);
        assert_eq!(
            block.bounding_box,
            Rect {
                left: 0,
                top: 0,
                right: 30,
                bottom: 28
            }
        );
        assert_eq!(block.corner_points.len(), 4);
        assert_eq!(block.lines.len(), 2);
        let line = &block.lines[0];
        assert_eq!(line.confidence, None);
        assert_eq!(line.angle, None);
        assert_eq!(line.languages, vec!["en-US".to_owned()]);
        assert_eq!(
            line.bounding_box,
            Rect {
                left: 0,
                top: 0,
                right: 22,
                bottom: 8
            }
        );
        assert_eq!(line.corner_points.len(), 4);
        assert_eq!(line.elements.len(), 2);
        let element = &line.elements[0];
        assert_eq!(element.text, "hello");
        assert!(element.symbols.is_empty());
        assert_eq!(element.confidence, None);
        assert_eq!(element.angle, None);
        assert_eq!(element.languages, vec!["en-US".to_owned()]);
        assert_eq!(
            element.bounding_box,
            Rect {
                left: 0,
                top: 0,
                right: 10,
                bottom: 8
            }
        );
        assert_eq!(element.corner_points.len(), 4);
    }
}
