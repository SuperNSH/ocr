use jni::{
    Env,
    objects::{JByteArray, JClass, JObject, JValue},
    signature::{FieldSignature, MethodSignature},
    strings::JNIString,
    sys::{jbyte, jint, jlong},
};

use super::{
    call_object, clear, field, java_string, load, method, new_object, not_available, static_field,
    static_object, system_class, with_env,
};
use crate::{
    backend::{CancelCall, RecognitionDone},
    error::{ErrorKind, OcrError},
    geometry::exif_turn,
    input::ImageInput,
    options::Script,
    platform::{ENGINE_LIMIT, Stop, run_bounded},
    text::{Point, RecognizedText, Rect, TextBlock, TextElement, TextLine, TextSymbol},
};

const TEXT_RECOGNITION: &str = "com/google/mlkit/vision/text/TextRecognition";
const INPUT_IMAGE: &str = "com/google/mlkit/vision/common/InputImage";
const TASKS: &str = "com/google/android/gms/tasks/Tasks";
const BITMAP: &str = "android/graphics/Bitmap";
const BITMAP_FACTORY: &str = "android/graphics/BitmapFactory";
const BITMAP_CONFIG: &str = "android/graphics/Bitmap$Config";
const MATRIX: &str = "android/graphics/Matrix";
const BYTE_ARRAY_STREAM: &str = "java/io/ByteArrayInputStream";
const EXIF: &str = "android/media/ExifInterface";
const TIME_UNIT: &str = "java/util/concurrent/TimeUnit";
const REFLECT_ARRAY: &str = "java/lang/reflect/Array";
const MLKIT_EXCEPTION: &str = "com.google.mlkit.common.MlKitException";
const TIMEOUT_EXCEPTION: &str = "java.util.concurrent.TimeoutException";

const GET_CLIENT: &str = "(Lcom/google/mlkit/vision/text/TextRecognizerOptionsInterface;)Lcom/google/mlkit/vision/text/TextRecognizer;";
const PROCESS: &str =
    "(Lcom/google/mlkit/vision/common/InputImage;)Lcom/google/android/gms/tasks/Task;";
const AWAIT: &str =
    "(Lcom/google/android/gms/tasks/Task;JLjava/util/concurrent/TimeUnit;)Ljava/lang/Object;";
const DECODE_BYTE_ARRAY: &str = "([BII)Landroid/graphics/Bitmap;";
const CREATE_BITMAP: &str = "([IIILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;";
const TURN_BITMAP: &str =
    "(Landroid/graphics/Bitmap;IIIILandroid/graphics/Matrix;Z)Landroid/graphics/Bitmap;";
const FROM_BITMAP: &str = "(Landroid/graphics/Bitmap;I)Lcom/google/mlkit/vision/common/InputImage;";
const CONFIG_FIELD: &str = "Landroid/graphics/Bitmap$Config;";
const TIME_UNIT_FIELD: &str = "Ljava/util/concurrent/TimeUnit;";
const INT_FIELD: &str = "I";
const BYTES_CTOR: &str = "([B)V";
const STREAM_CTOR: &str = "(Ljava/io/InputStream;)V";
const PLAIN_CTOR: &str = "()V";
const ATTRIBUTE_INT: &str = "(Ljava/lang/String;I)I";
const POST_ROTATE: &str = "(F)Z";
const POST_SCALE: &str = "(FF)Z";
const STRING_RETURN: &str = "()Ljava/lang/String;";
const CLASS_RETURN: &str = "()Ljava/lang/Class;";
const CAUSE_RETURN: &str = "()Ljava/lang/Throwable;";
const GET_LIST: &str = "()Ljava/util/List;";
const GET_RECT: &str = "()Landroid/graphics/Rect;";
const GET_POINTS: &str = "()[Landroid/graphics/Point;";
const FLOAT_RETURN: &str = "()F";
const INT_RETURN: &str = "()I";
const CLOSE: &str = "()V";
const LIST_GET: &str = "(I)Ljava/lang/Object;";
const ARRAY_LENGTH: &str = "(Ljava/lang/Object;)I";
const ARRAY_GET: &str = "(Ljava/lang/Object;I)Ljava/lang/Object;";

const SCRIPTS: [Script; 5] = [
    Script::Latin,
    Script::Chinese,
    Script::Devanagiri,
    Script::Japanese,
    Script::Korean,
];

struct OptionsSpec {
    class: &'static str,
    build: Build,
}

#[derive(Debug, PartialEq, Eq)]
enum Build {
    Default,
    Builder,
}

fn options_for_script(script: Script) -> OptionsSpec {
    let (class, build) = match script {
        Script::Latin => (
            "com/google/mlkit/vision/text/latin/TextRecognizerOptions",
            Build::Default,
        ),
        Script::Chinese => (
            "com/google/mlkit/vision/text/chinese/ChineseTextRecognizerOptions",
            Build::Builder,
        ),
        Script::Devanagiri => (
            "com/google/mlkit/vision/text/devanagari/DevanagariTextRecognizerOptions",
            Build::Builder,
        ),
        Script::Japanese => (
            "com/google/mlkit/vision/text/japanese/JapaneseTextRecognizerOptions",
            Build::Builder,
        ),
        Script::Korean => (
            "com/google/mlkit/vision/text/korean/KoreanTextRecognizerOptions",
            Build::Builder,
        ),
    };
    OptionsSpec { class, build }
}

pub(super) fn bundled(env: &mut Env<'_>, application: &JObject<'_>) -> Vec<Script> {
    let present = |env: &mut Env<'_>, name: &str| load(env, application, name).is_ok();
    let core = [TEXT_RECOGNITION, INPUT_IMAGE, TASKS];
    if !core.iter().all(|name| present(env, name)) {
        return Vec::new();
    }
    SCRIPTS
        .into_iter()
        .filter(|&script| present(env, options_for_script(script).class))
        .collect()
}

pub(super) fn start(
    script: Script,
    image: &ImageInput,
    done: RecognitionDone,
) -> Result<CancelCall, OcrError> {
    let image = image.clone();
    run_bounded(
        move |stop| with_env(|env, application| recognize(env, application, script, &image, stop)),
        done,
    )
}

fn recognize(
    env: &mut Env<'_>,
    application: &JObject<'_>,
    script: Script,
    image: &ImageInput,
    stop: &Stop,
) -> Result<RecognizedText, OcrError> {
    let recognition = app_class(env, application, TEXT_RECOGNITION)?;
    let input_image = app_class(env, application, INPUT_IMAGE)?;
    let tasks = app_class(env, application, TASKS)?;
    let options = options(env, application, script)?;
    let bitmap = bitmap(env, image)?;
    let input = static_object(
        env,
        &input_image,
        "fromBitmap",
        FROM_BITMAP,
        &[JValue::Object(&bitmap), JValue::Int(0)],
    )?;
    if stop.is_stopped() {
        return Err(OcrError::new(ErrorKind::Cancelled));
    }
    let client = static_object(
        env,
        &recognition,
        "getClient",
        GET_CLIENT,
        &[JValue::Object(&options)],
    )?;
    let held = env.new_global_ref(&client)?;
    // why: closing the client is the one way to make ML Kit give up a task in flight.
    stop.on_stop(move || {
        let _ = with_env(|env, _| {
            close(env, held.as_obj());
            Ok(())
        });
    });
    let text = await_text(env, &tasks, &client, &input);
    let answer = text.and_then(|text| read_text(env, &text));
    clear(env);
    close(env, &client);
    answer
}

fn app_class<'local>(
    env: &mut Env<'local>,
    application: &JObject<'_>,
    name: &str,
) -> Result<JClass<'local>, OcrError> {
    load(env, application, name).map_err(|_| not_available())
}

fn options<'local>(
    env: &mut Env<'local>,
    application: &JObject<'_>,
    script: Script,
) -> Result<JObject<'local>, OcrError> {
    let spec = options_for_script(script);
    let class = app_class(env, application, spec.class)?;
    match spec.build {
        Build::Default => {
            static_field(env, &class, "DEFAULT_OPTIONS", &format!("L{};", spec.class))
        }
        Build::Builder => {
            let builder_class = app_class(env, application, &format!("{}$Builder", spec.class))?;
            let builder = new_object(env, &builder_class, PLAIN_CTOR, &[])?;
            call_object(env, &builder, "build", &format!("()L{};", spec.class), &[])
        }
    }
}

fn await_text<'local>(
    env: &mut Env<'local>,
    tasks: &JClass<'_>,
    client: &JObject<'_>,
    input: &JObject<'_>,
) -> Result<JObject<'local>, OcrError> {
    let task = call_object(env, client, "process", PROCESS, &[JValue::Object(input)])?;
    let unit_class = system_class(env, TIME_UNIT)?;
    let seconds = static_field(env, &unit_class, "SECONDS", TIME_UNIT_FIELD)?;
    let sig = method(AWAIT)?;
    let awaited = env.call_static_method(
        tasks,
        JNIString::new("await"),
        MethodSignature::from(&sig),
        &[
            JValue::Object(&task),
            JValue::Long(ENGINE_LIMIT.as_secs() as jlong),
            JValue::Object(&seconds),
        ],
    );
    match awaited {
        Ok(text) => Ok(text.l()?),
        Err(error) => Err(task_failure(env).unwrap_or_else(|| error.into())),
    }
}

fn class_name(env: &mut Env<'_>, object: &JObject<'_>) -> Result<String, OcrError> {
    let class = call_object(env, object, "getClass", CLASS_RETURN, &[])?;
    let name = call_object(env, &class, "getName", STRING_RETURN, &[])?;
    java_string(env, name)
}

fn task_failure(env: &mut Env<'_>) -> Option<OcrError> {
    let thrown = env.exception_occurred()?;
    env.exception_clear();
    let thrown_class = class_name(env, &thrown).unwrap_or_default();
    if thrown_class == TIMEOUT_EXCEPTION {
        return Some(OcrError::new(ErrorKind::Timeout));
    }
    let cause = call_object(env, &thrown, "getCause", CAUSE_RETURN, &[])
        .ok()
        .filter(|cause| !cause.is_null());
    let Some(cause) = cause else {
        return Some(map_task_failure(&thrown_class, None));
    };
    let cause_class = class_name(env, &cause).unwrap_or_default();
    let code = if cause_class == MLKIT_EXCEPTION {
        int_of(env, &cause, "getErrorCode").ok()
    } else {
        None
    };
    Some(map_task_failure(&cause_class, code))
}

fn map_task_failure(class: &str, code: Option<i32>) -> OcrError {
    if class == MLKIT_EXCEPTION
        && let Some(code) = code
    {
        return OcrError::new(ErrorKind::Backend).with_status(i64::from(code));
    }
    OcrError::new(ErrorKind::Backend)
}

fn close(env: &mut Env<'_>, client: &JObject<'_>) {
    let Ok(sig) = method(CLOSE) else {
        return;
    };
    let _ = env.call_method(
        client,
        JNIString::new("close"),
        MethodSignature::from(&sig),
        &[],
    );
    clear(env);
}

fn rgba_to_argb(data: &[u8]) -> Vec<jint> {
    data.as_chunks::<4>()
        .0
        .iter()
        .map(|px| {
            ((u32::from(px[3]) << 24)
                | (u32::from(px[0]) << 16)
                | (u32::from(px[1]) << 8)
                | u32::from(px[2])) as jint
        })
        .collect()
}

fn bitmap<'local>(env: &mut Env<'local>, image: &ImageInput) -> Result<JObject<'local>, OcrError> {
    match image {
        ImageInput::Encoded(bytes) => {
            let array = env.new_byte_array(bytes.len())?;
            // SAFETY: `jbyte` is i8 and has u8's layout; only the sign bit's meaning differs.
            let raw =
                unsafe { std::slice::from_raw_parts(bytes.as_ptr().cast::<jbyte>(), bytes.len()) };
            array.set_region(env, 0, raw)?;
            let factory = system_class(env, BITMAP_FACTORY)?;
            let decoded = static_object(
                env,
                &factory,
                "decodeByteArray",
                DECODE_BYTE_ARRAY,
                &[
                    JValue::Object(&array),
                    JValue::Int(0),
                    JValue::Int(bytes.len() as jint),
                ],
            )?;
            if decoded.is_null() {
                return Err(OcrError::new(ErrorKind::InvalidImage));
            }
            upright(env, decoded, &array)
        }
        ImageInput::Rgba {
            width,
            height,
            data,
        } => {
            let pixels = rgba_to_argb(data);
            let array = env.new_int_array(pixels.len())?;
            array.set_region(env, 0, &pixels)?;
            let config_class = system_class(env, BITMAP_CONFIG)?;
            let config = static_field(env, &config_class, "ARGB_8888", CONFIG_FIELD)?;
            let bitmap_class = system_class(env, BITMAP)?;
            static_object(
                env,
                &bitmap_class,
                "createBitmap",
                CREATE_BITMAP,
                &[
                    JValue::Object(&array),
                    JValue::Int(*width as jint),
                    JValue::Int(*height as jint),
                    JValue::Object(&config),
                ],
            )
        }
    }
}

fn exif_orientation(env: &mut Env<'_>, bytes: &JByteArray<'_>) -> Result<i32, OcrError> {
    let stream_class = system_class(env, BYTE_ARRAY_STREAM)?;
    let stream = new_object(env, &stream_class, BYTES_CTOR, &[JValue::Object(bytes)])?;
    let exif_class = system_class(env, EXIF)?;
    let exif = new_object(env, &exif_class, STREAM_CTOR, &[JValue::Object(&stream)])?;
    let name = env.new_string("Orientation")?;
    let sig = method(ATTRIBUTE_INT)?;
    Ok(env
        .call_method(
            &exif,
            JNIString::new("getAttributeInt"),
            MethodSignature::from(&sig),
            &[JValue::Object(&name), JValue::Int(1)],
        )?
        .i()?)
}

fn upright<'local>(
    env: &mut Env<'local>,
    bitmap: JObject<'local>,
    bytes: &JByteArray<'_>,
) -> Result<JObject<'local>, OcrError> {
    let orientation = exif_orientation(env, bytes).unwrap_or(1);
    clear(env);
    let (degrees, mirrored) = exif_turn(orientation);
    if degrees == 0.0 && !mirrored {
        return Ok(bitmap);
    }
    let matrix_class = system_class(env, MATRIX)?;
    let matrix = new_object(env, &matrix_class, PLAIN_CTOR, &[])?;
    let rotate = method(POST_ROTATE)?;
    env.call_method(
        &matrix,
        JNIString::new("postRotate"),
        MethodSignature::from(&rotate),
        &[JValue::Float(degrees)],
    )?;
    if mirrored {
        let scale = method(POST_SCALE)?;
        env.call_method(
            &matrix,
            JNIString::new("postScale"),
            MethodSignature::from(&scale),
            &[JValue::Float(-1.0), JValue::Float(1.0)],
        )?;
    }
    let width = int_of(env, &bitmap, "getWidth")?;
    let height = int_of(env, &bitmap, "getHeight")?;
    let bitmap_class = system_class(env, BITMAP)?;
    static_object(
        env,
        &bitmap_class,
        "createBitmap",
        TURN_BITMAP,
        &[
            JValue::Object(&bitmap),
            JValue::Int(0),
            JValue::Int(0),
            JValue::Int(width),
            JValue::Int(height),
            JValue::Object(&matrix),
            JValue::Bool(true),
        ],
    )
}

fn int_of(env: &mut Env<'_>, node: &JObject<'_>, getter: &str) -> Result<i32, OcrError> {
    let sig = method(INT_RETURN)?;
    Ok(env
        .call_method(
            node,
            JNIString::new(getter),
            MethodSignature::from(&sig),
            &[],
        )?
        .i()?)
}

fn float_of(env: &mut Env<'_>, node: &JObject<'_>, getter: &str) -> Result<f32, OcrError> {
    let sig = method(FLOAT_RETURN)?;
    Ok(env
        .call_method(
            node,
            JNIString::new(getter),
            MethodSignature::from(&sig),
            &[],
        )?
        .f()?)
}

fn int_field(env: &mut Env<'_>, node: &JObject<'_>, name: &str) -> Result<i32, OcrError> {
    let sig = field(INT_FIELD)?;
    Ok(env
        .get_field(node, JNIString::new(name), FieldSignature::from(&sig))?
        .i()?)
}

fn text_of(env: &mut Env<'_>, node: &JObject<'_>, getter: &str) -> Result<String, OcrError> {
    let value = call_object(env, node, getter, STRING_RETURN, &[])?;
    java_string(env, value)
}

fn list_of<'local>(
    env: &mut Env<'local>,
    node: &JObject<'_>,
    getter: &str,
) -> Result<Vec<JObject<'local>>, OcrError> {
    let list = call_object(env, node, getter, GET_LIST, &[])?;
    let count = int_of(env, &list, "size")?;
    (0..count)
        .map(|index| call_object(env, &list, "get", LIST_GET, &[JValue::Int(index)]))
        .collect()
}

fn read_text(env: &mut Env<'_>, text: &JObject<'_>) -> Result<RecognizedText, OcrError> {
    let full = text_of(env, text, "getText")?;
    let mut blocks = Vec::new();
    for block in list_of(env, text, "getTextBlocks")? {
        let mut lines = Vec::new();
        for line in list_of(env, &block, "getLines")? {
            lines.push(read_line(env, &line)?);
        }
        blocks.push(TextBlock {
            text: text_of(env, &block, "getText")?,
            lines,
            bounding_box: rect_of(env, &block)?,
            languages: languages_of(env, &block)?,
            corner_points: points_of(env, &block)?,
        });
    }
    Ok(RecognizedText { text: full, blocks })
}

fn read_line(env: &mut Env<'_>, line: &JObject<'_>) -> Result<TextLine, OcrError> {
    let mut elements = Vec::new();
    for element in list_of(env, line, "getElements")? {
        let mut symbols = Vec::new();
        for symbol in list_of(env, &element, "getSymbols")? {
            symbols.push(TextSymbol {
                text: text_of(env, &symbol, "getText")?,
                bounding_box: rect_of(env, &symbol)?,
                languages: languages_of(env, &symbol)?,
                corner_points: points_of(env, &symbol)?,
                confidence: Some(float_of(env, &symbol, "getConfidence")?),
                angle: Some(float_of(env, &symbol, "getAngle")?),
            });
        }
        elements.push(TextElement {
            text: text_of(env, &element, "getText")?,
            symbols,
            bounding_box: rect_of(env, &element)?,
            languages: languages_of(env, &element)?,
            corner_points: points_of(env, &element)?,
            confidence: Some(float_of(env, &element, "getConfidence")?),
            angle: Some(float_of(env, &element, "getAngle")?),
        });
    }
    Ok(TextLine {
        text: text_of(env, line, "getText")?,
        elements,
        bounding_box: rect_of(env, line)?,
        languages: languages_of(env, line)?,
        corner_points: points_of(env, line)?,
        confidence: Some(float_of(env, line, "getConfidence")?),
        angle: Some(float_of(env, line, "getAngle")?),
    })
}

fn rect_of(env: &mut Env<'_>, node: &JObject<'_>) -> Result<Rect, OcrError> {
    let rect = call_object(env, node, "getBoundingBox", GET_RECT, &[])?;
    if rect.is_null() {
        return Ok(Rect::default());
    }
    Ok(Rect {
        left: int_field(env, &rect, "left")?,
        top: int_field(env, &rect, "top")?,
        right: int_field(env, &rect, "right")?,
        bottom: int_field(env, &rect, "bottom")?,
    })
}

fn points_of(env: &mut Env<'_>, node: &JObject<'_>) -> Result<Vec<Point>, OcrError> {
    let points = call_object(env, node, "getCornerPoints", GET_POINTS, &[])?;
    if points.is_null() {
        return Ok(Vec::new());
    }
    let arrays = system_class(env, REFLECT_ARRAY)?;
    let length_sig = method(ARRAY_LENGTH)?;
    let length = env
        .call_static_method(
            &arrays,
            JNIString::new("getLength"),
            MethodSignature::from(&length_sig),
            &[JValue::Object(&points)],
        )?
        .i()?;
    let mut out = Vec::new();
    for index in 0..length {
        let point = static_object(
            env,
            &arrays,
            "get",
            ARRAY_GET,
            &[JValue::Object(&points), JValue::Int(index)],
        )?;
        out.push(Point {
            x: int_field(env, &point, "x")?,
            y: int_field(env, &point, "y")?,
        });
    }
    Ok(out)
}

fn languages_of(env: &mut Env<'_>, node: &JObject<'_>) -> Result<Vec<String>, OcrError> {
    Ok(vec![text_of(env, node, "getRecognizedLanguage")?])
}

#[cfg(test)]
mod tests {
    use jni::signature::{RuntimeFieldSignature, RuntimeMethodSignature};

    use super::*;

    #[test]
    fn each_script_maps_to_its_ml_kit_options_class() {
        let cases = [
            (
                Script::Latin,
                "com/google/mlkit/vision/text/latin/TextRecognizerOptions",
                Build::Default,
            ),
            (
                Script::Chinese,
                "com/google/mlkit/vision/text/chinese/ChineseTextRecognizerOptions",
                Build::Builder,
            ),
            (
                Script::Devanagiri,
                "com/google/mlkit/vision/text/devanagari/DevanagariTextRecognizerOptions",
                Build::Builder,
            ),
            (
                Script::Japanese,
                "com/google/mlkit/vision/text/japanese/JapaneseTextRecognizerOptions",
                Build::Builder,
            ),
            (
                Script::Korean,
                "com/google/mlkit/vision/text/korean/KoreanTextRecognizerOptions",
                Build::Builder,
            ),
        ];
        for (script, class, build) in cases {
            let spec = options_for_script(script);
            assert_eq!(spec.class, class);
            assert_eq!(spec.build, build);
        }
    }

    #[test]
    fn rgba_bytes_pack_into_argb_ints() {
        let pixels = rgba_to_argb(&[0x11, 0x22, 0x33, 0xFF, 0x00, 0x10, 0x20, 0x80]);
        assert_eq!(
            pixels,
            vec![0xFF_11_22_33u32 as jint, 0x80_00_10_20u32 as jint]
        );
        assert_eq!(rgba_to_argb(&[0x01, 0x02, 0x03, 0x04, 0x05]).len(), 1);
    }

    #[test]
    fn every_signature_string_parses() {
        let methods = [
            GET_CLIENT,
            PROCESS,
            AWAIT,
            DECODE_BYTE_ARRAY,
            CREATE_BITMAP,
            TURN_BITMAP,
            FROM_BITMAP,
            BYTES_CTOR,
            STREAM_CTOR,
            PLAIN_CTOR,
            ATTRIBUTE_INT,
            POST_ROTATE,
            POST_SCALE,
            STRING_RETURN,
            CLASS_RETURN,
            CAUSE_RETURN,
            GET_LIST,
            GET_RECT,
            GET_POINTS,
            FLOAT_RETURN,
            INT_RETURN,
            CLOSE,
            LIST_GET,
            ARRAY_LENGTH,
            ARRAY_GET,
        ];
        for descriptor in methods {
            assert!(
                RuntimeMethodSignature::from_str(descriptor).is_ok(),
                "{descriptor}"
            );
        }
        for descriptor in [CONFIG_FIELD, TIME_UNIT_FIELD, INT_FIELD] {
            assert!(
                RuntimeFieldSignature::from_str(descriptor).is_ok(),
                "{descriptor}"
            );
        }
    }

    #[test]
    fn the_load_bearing_signatures_say_exactly_this() {
        assert_eq!(
            GET_CLIENT,
            "(Lcom/google/mlkit/vision/text/TextRecognizerOptionsInterface;)Lcom/google/mlkit/vision/text/TextRecognizer;"
        );
        assert_eq!(
            PROCESS,
            "(Lcom/google/mlkit/vision/common/InputImage;)Lcom/google/android/gms/tasks/Task;"
        );
        assert_eq!(DECODE_BYTE_ARRAY, "([BII)Landroid/graphics/Bitmap;");
        assert_eq!(
            CREATE_BITMAP,
            "([IIILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;"
        );
        assert_eq!(
            FROM_BITMAP,
            "(Landroid/graphics/Bitmap;I)Lcom/google/mlkit/vision/common/InputImage;"
        );
        assert_eq!(FLOAT_RETURN, "()F");
    }

    #[test]
    fn an_ml_kit_failure_keeps_its_platform_code() {
        let error = map_task_failure(MLKIT_EXCEPTION, Some(13));
        assert_eq!(error.kind(), ErrorKind::Backend);
        assert_eq!(error.status(), Some(13));
        assert_eq!(map_task_failure("java.io.IOException", None).status(), None);
        assert_eq!(map_task_failure(MLKIT_EXCEPTION, None).status(), None);
        assert_eq!(
            map_task_failure("java.io.IOException", Some(7)).kind(),
            ErrorKind::Backend
        );
    }
}
