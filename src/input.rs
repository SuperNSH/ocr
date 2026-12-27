use crate::error::{ErrorKind, OcrError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageInput {
    Encoded(Vec<u8>),
    Rgba {
        width: u32,
        height: u32,
        data: Vec<u8>,
    },
}

impl ImageInput {
    pub fn from_path(path: &str) -> Result<Self, OcrError> {
        if path.trim().is_empty() {
            return Err(invalid_image());
        }
        if path.starts_with("content://") || path.starts_with("android.resource://") {
            return read_content(path).map(Self::Encoded);
        }
        let file = match path.strip_prefix("file://") {
            Some(rest) => file_uri_path(rest, cfg!(windows)).ok_or_else(io_failed)?,
            None => path.to_owned(),
        };
        std::fs::read(file)
            .map(Self::Encoded)
            .map_err(|_| io_failed())
    }

    pub fn validate(&self) -> Result<(), OcrError> {
        match self {
            ImageInput::Encoded(bytes) if bytes.is_empty() => Err(invalid_image()),
            ImageInput::Encoded(_) => Ok(()),
            ImageInput::Rgba {
                width,
                height,
                data,
            } => {
                if *width == 0 || *height == 0 {
                    return Err(invalid_image());
                }
                let expected = u64::from(*width)
                    .checked_mul(u64::from(*height))
                    .and_then(|pixels| pixels.checked_mul(4));
                if expected != Some(data.len() as u64) {
                    return Err(invalid_image());
                }
                Ok(())
            }
        }
    }
}

fn invalid_image() -> OcrError {
    OcrError::new(ErrorKind::InvalidImage)
}

fn io_failed() -> OcrError {
    OcrError::new(ErrorKind::IoFailed)
}

#[cfg(target_os = "android")]
fn read_content(uri: &str) -> Result<Vec<u8>, OcrError> {
    crate::platform::read_content(uri)
}

#[cfg(not(target_os = "android"))]
fn read_content(_uri: &str) -> Result<Vec<u8>, OcrError> {
    Err(io_failed())
}

fn file_uri_path(rest: &str, windows: bool) -> Option<String> {
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let high = char::from(rest.next()?).to_digit(16)?;
            let low = char::from(rest.next()?).to_digit(16)?;
            bytes.push((high * 16 + low) as u8);
        } else {
            bytes.push(byte);
        }
    }
    let mut decoded = String::from_utf8(bytes).ok()?;
    if windows && decoded.as_bytes().get(2) == Some(&b':') {
        decoded.remove(0);
    }
    Some(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_encoded_bytes_are_invalid() {
        assert_eq!(
            ImageInput::Encoded(Vec::new())
                .validate()
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidImage
        );
    }

    #[test]
    fn a_file_uri_names_a_local_path() {
        assert_eq!(
            file_uri_path("/tmp/a%20b%C3%A9.png", false).as_deref(),
            Some("/tmp/a bé.png")
        );
        assert_eq!(
            file_uri_path("localhost/tmp/a.png", false).as_deref(),
            Some("/tmp/a.png")
        );
        assert_eq!(
            file_uri_path("/C:/scans/a.png", true).as_deref(),
            Some("C:/scans/a.png")
        );
        for bad in ["server/share/a.png", "/a%2", "/a%zz", "/%ff"] {
            assert_eq!(file_uri_path(bad, false), None, "{bad}");
        }
    }

    #[test]
    fn a_path_and_a_file_uri_read_the_same_bytes() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/LICENSE");
        let bytes = std::fs::read(file).unwrap();
        let uri = if cfg!(windows) {
            format!("file:///{}", file.replace('\\', "/"))
        } else {
            format!("file://{file}")
        };
        for path in [file.to_owned(), uri] {
            assert_eq!(
                ImageInput::from_path(&path),
                Ok(ImageInput::Encoded(bytes.clone())),
                "{path}"
            );
        }
    }

    #[test]
    fn an_unreadable_path_says_why() {
        let kind = |path| ImageInput::from_path(path).unwrap_err().kind();
        assert_eq!(kind(" "), ErrorKind::InvalidImage);
        assert_eq!(kind("/nsh-ocr/does-not-exist"), ErrorKind::IoFailed);
        assert_eq!(kind("file://server/share.png"), ErrorKind::IoFailed);
    }

    #[test]
    fn non_empty_encoded_bytes_pass() {
        assert_eq!(ImageInput::Encoded(vec![1, 2, 3, 4]).validate(), Ok(()));
    }

    #[test]
    fn zero_dimensions_are_invalid() {
        let torn = [
            ImageInput::Rgba {
                width: 0,
                height: 2,
                data: Vec::new(),
            },
            ImageInput::Rgba {
                width: 2,
                height: 0,
                data: Vec::new(),
            },
        ];
        for image in torn {
            assert_eq!(
                image.validate().unwrap_err().kind(),
                ErrorKind::InvalidImage
            );
        }
    }

    #[test]
    fn a_size_mismatch_is_invalid_and_a_match_passes() {
        let torn = ImageInput::Rgba {
            width: 2,
            height: 2,
            data: vec![0; 15],
        };
        assert_eq!(torn.validate().unwrap_err().kind(), ErrorKind::InvalidImage);
        let whole = ImageInput::Rgba {
            width: 2,
            height: 2,
            data: vec![0; 16],
        };
        assert_eq!(whole.validate(), Ok(()));
    }

    #[test]
    fn dimensions_large_enough_to_overflow_32_bit_usize_are_measured_in_u64() {
        let torn = ImageInput::Rgba {
            width: u32::MAX,
            height: u32::MAX,
            data: Vec::new(),
        };
        assert_eq!(torn.validate().unwrap_err().kind(), ErrorKind::InvalidImage);
    }
}
