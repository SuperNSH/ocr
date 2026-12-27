use nsh_ocr::{ImageInput, OcrError, RecognitionOptions, TextRecognizer};

pub async fn read_text(png: Vec<u8>) -> Result<String, OcrError> {
    let recognizer = TextRecognizer::new();
    let image = ImageInput::Encoded(png);
    let recognized = recognizer
        .process_image(&image, &RecognitionOptions::default())
        .await?;
    Ok(recognized.text)
}
