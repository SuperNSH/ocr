use crate::error::{ErrorKind, OcrError};

#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Script {
    #[default]
    Latin,
    Chinese,
    Devanagiri,
    Japanese,
    Korean,
}

impl Script {
    pub fn name(self) -> &'static str {
        match self {
            Script::Latin => "latin",
            Script::Chinese => "chinese",
            Script::Devanagiri => "devanagari",
            Script::Japanese => "japanese",
            Script::Korean => "korean",
        }
    }

    pub fn primary_language(self) -> &'static str {
        match self {
            Script::Latin => "en-US",
            Script::Chinese => "zh-Hans",
            Script::Devanagiri => "hi-IN",
            Script::Japanese => "ja-JP",
            Script::Korean => "ko-KR",
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecognitionOptions {
    pub script: Script,
    pub languages: Vec<String>,
    pub timeout_ms: Option<u64>,
}

impl RecognitionOptions {
    pub(crate) fn validate(&self) -> Result<(), OcrError> {
        if self.timeout_ms == Some(0) || self.languages.iter().any(|tag| tag.trim().is_empty()) {
            return Err(OcrError::new(ErrorKind::InvalidArgument));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_script_has_the_name_and_language_tsx_uses() {
        let table = [
            (Script::Latin, "latin", "en-US"),
            (Script::Chinese, "chinese", "zh-Hans"),
            (Script::Devanagiri, "devanagari", "hi-IN"),
            (Script::Japanese, "japanese", "ja-JP"),
            (Script::Korean, "korean", "ko-KR"),
        ];
        for (script, name, language) in table {
            assert_eq!(script.name(), name);
            assert_eq!(script.primary_language(), language);
        }
    }

    #[test]
    fn default_options_are_latin_without_a_timeout() {
        assert_eq!(Script::default(), Script::Latin);
        assert_eq!(
            RecognitionOptions::default(),
            RecognitionOptions {
                script: Script::Latin,
                languages: Vec::new(),
                timeout_ms: None,
            }
        );
    }

    #[test]
    fn a_blank_language_and_a_zero_timeout_are_refused() {
        let blank = RecognitionOptions {
            languages: vec![" ".to_owned()],
            ..RecognitionOptions::default()
        };
        let zero = RecognitionOptions {
            timeout_ms: Some(0),
            ..RecognitionOptions::default()
        };
        for options in [blank, zero] {
            assert_eq!(
                options.validate().unwrap_err().kind(),
                ErrorKind::InvalidArgument
            );
        }
        assert_eq!(RecognitionOptions::default().validate(), Ok(()));
    }
}
