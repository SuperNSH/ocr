#![cfg(any(target_vendor = "apple", target_os = "windows", target_os = "linux"))]

mod engine_support;

use engine_support::{UPRIGHT, block_on, encoded, load_models};
use nsh_ocr::{ImageInput, RecognizedText, TextLine, TextRecognizer};

const ROTATED: &[u8] = include_bytes!("fixtures/hello-ocr-exif6.jpg");
const TILTED: &[u8] = include_bytes!("fixtures/hello-ocr-tilted.png");
const SMALL_PRINT: &[u8] = include_bytes!("fixtures/page-8pt.png");
const SMALL_PRINT_TEXT: &str = include_str!("fixtures/page-8pt.txt");

fn first_line(text: &RecognizedText) -> &TextLine {
    text.blocks
        .iter()
        .flat_map(|block| &block.lines)
        .next()
        .expect("a line was read")
}

fn read(image: &ImageInput) -> RecognizedText {
    load_models();
    block_on(async {
        TextRecognizer::new()
            .process_image(image, &Default::default())
            .await
    })
    .expect("the platform engine answers")
}

fn says_hello_ocr(text: &str) {
    let upper = text.to_uppercase();
    assert!(
        upper.contains("HELLO") && upper.contains("OCR"),
        "the engine read {text:?}"
    );
}

#[test]
fn the_platform_engine_lists_a_language() {
    load_models();
    let languages = block_on(TextRecognizer::new().supported_languages()).unwrap();
    println!("supported languages: {languages:?}");
    assert!(languages.iter().any(|language| language.starts_with("en")));
}

#[test]
fn reads_the_text() {
    says_hello_ocr(&read(&encoded(UPRIGHT)).text);
}

#[test]
fn gives_a_box_for_each_word() {
    let text = read(&encoded(UPRIGHT));
    let line = first_line(&text);
    let words: Vec<&str> = line
        .elements
        .iter()
        .map(|word| word.text.as_str())
        .collect();
    assert_eq!(words.len(), 2, "words: {words:?}");
    assert!(line.elements[0].bounding_box.right <= line.elements[1].bounding_box.left + 10);
    for word in &line.elements {
        assert_eq!(word.corner_points.len(), 4);
    }
}

#[test]
fn reads_a_photo_the_way_its_exif_orientation_shows_it() {
    let text = read(&encoded(ROTATED));
    says_hello_ocr(&text.text);
    let bounds = text.blocks[0].bounding_box;
    assert!(
        bounds.right - bounds.left > bounds.bottom - bounds.top,
        "the box is not in the displayed image's pixels: {bounds:?}"
    );
    assert!(bounds.right <= 905 && bounds.bottom <= 265, "{bounds:?}");
}

#[test]
fn follows_tilted_text() {
    let text = read(&encoded(TILTED));
    let line = first_line(&text);
    let corners = &line.corner_points;
    assert_eq!(corners.len(), 4, "{corners:?}");
    assert!(
        corners[1].y - corners[0].y > 40,
        "the top edge does not follow the slant: {corners:?}"
    );
    let angle = line.angle.expect("the line has an angle");
    assert!((4.0..12.0).contains(&angle), "angle {angle}");
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| {
            word.chars()
                .filter(|letter| letter.is_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        })
        .filter(|word| !word.is_empty())
        .collect()
}

#[test]
fn reads_8_point_print_on_an_a4_page_scanned_at_300_dpi() {
    let text = read(&encoded(SMALL_PRINT)).text;
    let mut unclaimed = words(&text);
    let expected = words(SMALL_PRINT_TEXT);
    let mut missed = Vec::new();
    for word in &expected {
        match unclaimed.iter().position(|read| read == word) {
            Some(at) => drop(unclaimed.swap_remove(at)),
            None => missed.push(word),
        }
    }
    assert!(
        missed.len() * 10 <= expected.len(),
        "{} of {} words missed: {missed:?} in {text:?}",
        missed.len(),
        expected.len()
    );
}

#[test]
fn reads_an_image_past_the_engine_s_size_limit_in_its_own_pixels() {
    let small = image::load_from_memory(UPRIGHT).unwrap();
    let large = small.resize_exact(10_800, 3_120, image::imageops::FilterType::Triangle);
    let large = large.into_rgba8();
    let text = read(&ImageInput::Rgba {
        width: large.width(),
        height: large.height(),
        data: large.into_raw(),
    });
    says_hello_ocr(&text.text);
    let bounds = text.blocks[0].bounding_box;
    assert!(
        bounds.right > 6_000,
        "the box was not scaled back to the input: {bounds:?}"
    );
}
