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

// why: the Latin-script languages of https://developers.google.com/ml-kit/vision/text-recognition/v2/languages
#[cfg(any(test, target_os = "android"))]
const ML_KIT_LATIN: &[&str] = &[
    "af", "az", "bs", "ca", "ceb", "cs", "cy", "da", "de", "en", "eo", "es", "et", "eu", "fi",
    "fil", "fr", "ga", "gl", "hr", "ht", "hu", "id", "is", "it", "jv", "la", "lt", "lv", "ms",
    "mt", "nb", "nl", "nn", "no", "pl", "pt", "ro", "sk", "sl", "sq", "sv", "sw", "tl", "tr", "uz",
    "vi", "zu",
];

#[cfg(any(test, target_os = "android"))]
fn script_of(tag: &str) -> Option<Script> {
    let written_in = tag
        .split(['-', '_'])
        .nth(1)
        .filter(|part| part.len() == 4 && part.bytes().all(|byte| byte.is_ascii_alphabetic()));
    if let Some(written_in) = written_in {
        return match written_in.to_ascii_lowercase().as_str() {
            "latn" => Some(Script::Latin),
            "hani" | "hans" | "hant" => Some(Script::Chinese),
            "hira" | "jpan" | "kana" => Some(Script::Japanese),
            "hang" | "kore" => Some(Script::Korean),
            "deva" => Some(Script::Devanagiri),
            _ => None,
        };
    }
    match primary(tag).as_str() {
        "zh" | "yue" => Some(Script::Chinese),
        "ja" => Some(Script::Japanese),
        "ko" => Some(Script::Korean),
        "hi" | "mr" | "ne" | "sa" => Some(Script::Devanagiri),
        language => ML_KIT_LATIN.contains(&language).then_some(Script::Latin),
    }
}

// why: ML Kit's Chinese, Devanagari, Japanese and Korean models also read Latin.
#[cfg(any(test, target_os = "android"))]
fn one_model_for(tags: &[String]) -> Option<Script> {
    tags.iter()
        .try_fold(Script::Latin, |model, tag| match (model, script_of(tag)?) {
            (model, Script::Latin) => Some(model),
            (Script::Latin, script) => Some(script),
            (model, script) => (model == script).then_some(model),
        })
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
        Some(options.script)
    } else {
        one_model_for(&options.languages)
    };
    match script {
        Some(script) if bundled.contains(&script) => Ok(Route::MlKit(script)),
        Some(Script::Latin) if ocrs_reads(options) => Ok(Route::Ocrs),
        _ => Err(OcrError::new(ErrorKind::UnsupportedLanguage)),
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
    fn android_refuses_a_language_no_bundled_model_reads() {
        let all = [
            Script::Latin,
            Script::Chinese,
            Script::Devanagiri,
            Script::Japanese,
            Script::Korean,
        ];
        let route = |languages: &[&str]| android_route(&options(Script::Latin, languages), &all);
        for refused in [
            &["ru-RU"][..],
            &["ar"],
            &["el-GR"],
            &["th-TH"],
            &["th-u-nu-latn"],
            &["sr"],
            &["sr-Cyrl-RS"],
            &["en", "ru"],
            &["ja", "ko"],
        ] {
            assert_eq!(
                route(refused).map_err(|error| error.kind()),
                Err(ErrorKind::UnsupportedLanguage),
                "{refused:?}"
            );
        }
        for (languages, script) in [
            (&["sr-Latn-RS"][..], Script::Latin),
            (&["ru_Latn"], Script::Latin),
            (&["nb-NO", "fil"], Script::Latin),
            (&["en-US-u-nu-thai"], Script::Latin),
            (&["zh-Hant-TW", "en"], Script::Chinese),
            (&["mr-IN", "hi"], Script::Devanagiri),
        ] {
            assert_eq!(route(languages), Ok(Route::MlKit(script)), "{languages:?}");
        }
    }

    #[test]
    fn android_lists_what_it_can_read() {
        assert_eq!(android_languages(&[]), ["en"]);
        assert_eq!(android_languages(&[Script::Latin]), ["en-US"]);
        assert_eq!(android_languages(&[Script::Korean]), ["ko-KR", "en"]);
    }
}
