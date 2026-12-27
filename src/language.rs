use crate::options::RecognitionOptions;
#[cfg(any(test, target_os = "android"))]
use crate::{
    error::{ErrorKind, OcrError},
    options::Script,
};

pub(crate) fn requested(options: &RecognitionOptions) -> Vec<String> {
    if options.languages.is_empty() {
        vec![options.script.primary_language().to_owned()]
    } else {
        options.languages.clone()
    }
}

#[cfg(any(
    test,
    target_os = "linux",
    target_os = "android",
    target_os = "windows",
    target_arch = "wasm32"
))]
pub(crate) fn primary(tag: &str) -> String {
    tag.split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

#[cfg(any(test, target_vendor = "apple"))]
pub(crate) fn matching<'a>(supported: &'a [String], tag: &str) -> Option<&'a String> {
    supported
        .iter()
        .find(|language| language.eq_ignore_ascii_case(tag))
        .or_else(|| {
            let prefix = format!("{}-", tag.to_ascii_lowercase());
            supported
                .iter()
                .find(|language| language.to_ascii_lowercase().starts_with(&prefix))
        })
}

#[cfg(any(
    test,
    target_os = "linux",
    target_os = "android",
    target_arch = "wasm32"
))]
pub(crate) fn ocrs_reads(options: &RecognitionOptions) -> bool {
    requested(options).iter().all(|tag| primary(tag) == "en")
}

#[cfg(any(test, target_os = "android"))]
fn script_of(tag: &str) -> Script {
    match primary(tag).as_str() {
        "zh" | "yue" => Script::Chinese,
        "ja" => Script::Japanese,
        "ko" => Script::Korean,
        "hi" | "mr" | "ne" | "sa" => Script::Devanagiri,
        _ => Script::Latin,
    }
}

#[cfg(any(test, target_os = "android"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    MlKit(Script),
    Ocrs,
}

#[cfg(any(test, target_os = "android"))]
pub(crate) fn android_route(
    options: &RecognitionOptions,
    bundled: &[Script],
) -> Result<Route, OcrError> {
    let script = if options.languages.is_empty() {
        options.script
    } else {
        // why: ML Kit's Chinese, Devanagari, Japanese and Korean models also read Latin.
        options
            .languages
            .iter()
            .map(|tag| script_of(tag))
            .find(|&script| script != Script::Latin)
            .unwrap_or(Script::Latin)
    };
    if bundled.contains(&script) {
        Ok(Route::MlKit(script))
    } else if script == Script::Latin && ocrs_reads(options) {
        Ok(Route::Ocrs)
    } else {
        Err(OcrError::new(ErrorKind::UnsupportedLanguage))
    }
}

#[cfg(any(test, target_os = "android"))]
pub(crate) fn android_languages(bundled: &[Script]) -> Vec<String> {
    let mut languages: Vec<String> = bundled
        .iter()
        .map(|script| script.primary_language().to_owned())
        .collect();
    if !bundled.contains(&Script::Latin) {
        languages.push("en".to_owned());
    }
    languages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(script: Script, languages: &[&str]) -> RecognitionOptions {
        RecognitionOptions {
            script,
            languages: languages.iter().map(|&tag| tag.to_owned()).collect(),
            timeout_ms: None,
        }
    }

    #[test]
    fn named_languages_win_over_the_script() {
        assert_eq!(requested(&options(Script::Korean, &[])), ["ko-KR"]);
        assert_eq!(
            requested(&options(Script::Korean, &["fr-FR", "ru"])),
            ["fr-FR", "ru"]
        );
    }

    #[test]
    fn a_tag_matches_itself_or_a_regional_form() {
        let supported = ["en-US".to_owned(), "fr-FR".to_owned(), "zh-Hans".to_owned()];
        assert_eq!(
            matching(&supported, "FR-fr").map(String::as_str),
            Some("fr-FR")
        );
        assert_eq!(
            matching(&supported, "fr").map(String::as_str),
            Some("fr-FR")
        );
        assert_eq!(matching(&supported, "f"), None);
        assert_eq!(matching(&supported, "de"), None);
    }

    #[test]
    fn ocrs_reads_english_alone() {
        assert!(ocrs_reads(&options(Script::Latin, &[])));
        assert!(ocrs_reads(&options(Script::Latin, &["en-GB", "en_US"])));
        assert!(!ocrs_reads(&options(Script::Latin, &["en", "fr"])));
        assert!(!ocrs_reads(&options(Script::Japanese, &[])));
    }

    #[test]
    fn android_uses_ml_kit_only_for_the_scripts_the_app_bundles() {
        let latin = options(Script::Latin, &[]);
        let french = options(Script::Latin, &["fr-FR"]);
        let japanese = options(Script::Japanese, &[]);
        let chinese = options(Script::Latin, &["zh-Hans"]);
        let mixed = options(Script::Latin, &["en", "ja-JP"]);
        assert_eq!(
            android_route(&mixed, &[Script::Latin, Script::Japanese]),
            Ok(Route::MlKit(Script::Japanese))
        );
        assert_eq!(
            android_route(&mixed, &[Script::Latin]).unwrap_err().kind(),
            ErrorKind::UnsupportedLanguage
        );
        assert_eq!(android_route(&latin, &[]), Ok(Route::Ocrs));
        assert_eq!(
            android_route(&latin, &[Script::Latin]),
            Ok(Route::MlKit(Script::Latin))
        );
        assert_eq!(
            android_route(&french, &[Script::Latin]),
            Ok(Route::MlKit(Script::Latin))
        );
        assert_eq!(
            android_route(&chinese, &[Script::Latin, Script::Chinese]),
            Ok(Route::MlKit(Script::Chinese))
        );
        for refused in [
            android_route(&french, &[]),
            android_route(&japanese, &[Script::Latin]),
            android_route(&chinese, &[]),
        ] {
            assert_eq!(refused.unwrap_err().kind(), ErrorKind::UnsupportedLanguage);
        }
    }

    #[test]
    fn android_lists_what_it_can_read() {
        assert_eq!(android_languages(&[]), ["en"]);
        assert_eq!(android_languages(&[Script::Latin]), ["en-US"]);
        assert_eq!(android_languages(&[Script::Korean]), ["ko-KR", "en"]);
    }
}
