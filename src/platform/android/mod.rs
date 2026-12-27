mod mlkit;

use std::{panic::catch_unwind, sync::OnceLock};

use jni::{
    Env,
    objects::{JClass, JObject, JString, JValue},
    signature::{FieldSignature, MethodSignature, RuntimeFieldSignature, RuntimeMethodSignature},
    strings::JNIString,
    sys::{jbyte, jsize},
    vm::JavaVM,
};

use crate::{
    backend::{Backend, BackendFuture, CancelCall, RecognitionDone},
    error::{ErrorKind, OcrError},
    input::ImageInput,
    language::{Route, android_languages, android_route},
    options::{RecognitionOptions, Script},
};

const CHUNK: usize = 64 * 1024;
const LARGEST_CONTENT: usize = 256 * 1024 * 1024;

const GET_CLASS_LOADER: &str = "()Ljava/lang/ClassLoader;";
const LOAD_CLASS: &str = "(Ljava/lang/String;)Ljava/lang/Class;";
const URI_PARSE: &str = "(Ljava/lang/String;)Landroid/net/Uri;";
const GET_CONTENT_RESOLVER: &str = "()Landroid/content/ContentResolver;";
const OPEN_INPUT_STREAM: &str = "(Landroid/net/Uri;)Ljava/io/InputStream;";
const READ: &str = "([B)I";
const CLOSE: &str = "()V";

pub(crate) struct NativeBackend;

impl From<jni::errors::Error> for OcrError {
    fn from(_: jni::errors::Error) -> Self {
        OcrError::new(ErrorKind::Backend)
    }
}

fn not_available() -> OcrError {
    OcrError::new(ErrorKind::NotAvailable)
}

fn io_failed() -> OcrError {
    OcrError::new(ErrorKind::IoFailed)
}

fn with_env<T>(
    run: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> Result<T, OcrError>,
) -> Result<T, OcrError> {
    // why: ndk-context panics instead of failing when the host app never set it up.
    let context = catch_unwind(ndk_context::android_context).map_err(|_| not_available())?;
    // SAFETY: NSH puts the process's own VM in ndk-context, and a VM lives as long as the process.
    let vm = unsafe { JavaVM::from_raw(context.vm().cast()) };
    vm.attach_current_thread(|env| {
        // SAFETY: NSH keeps a global reference to the application context in ndk-context.
        let application = unsafe { JObject::from_raw(env, context.context().cast()) };
        let answer = run(env, &application);
        clear(env);
        answer
    })
}

fn clear(env: &Env<'_>) {
    if env.exception_check() {
        env.exception_clear();
    }
}

fn method(descriptor: &str) -> Result<RuntimeMethodSignature, OcrError> {
    RuntimeMethodSignature::from_str(descriptor).map_err(OcrError::from)
}

fn field(descriptor: &str) -> Result<RuntimeFieldSignature, OcrError> {
    RuntimeFieldSignature::from_str(descriptor).map_err(OcrError::from)
}

fn system_class<'local>(env: &mut Env<'local>, name: &str) -> Result<JClass<'local>, OcrError> {
    Ok(env.find_class(JNIString::new(name))?)
}

fn call_object<'local>(
    env: &mut Env<'local>,
    node: &JObject<'_>,
    name: &str,
    descriptor: &str,
    args: &[JValue],
) -> Result<JObject<'local>, OcrError> {
    let sig = method(descriptor)?;
    Ok(env
        .call_method(
            node,
            JNIString::new(name),
            MethodSignature::from(&sig),
            args,
        )?
        .l()?)
}

fn static_object<'local>(
    env: &mut Env<'local>,
    class: &JClass<'_>,
    name: &str,
    descriptor: &str,
    args: &[JValue],
) -> Result<JObject<'local>, OcrError> {
    let sig = method(descriptor)?;
    Ok(env
        .call_static_method(
            class,
            JNIString::new(name),
            MethodSignature::from(&sig),
            args,
        )?
        .l()?)
}

fn static_field<'local>(
    env: &mut Env<'local>,
    class: &JClass<'_>,
    name: &str,
    descriptor: &str,
) -> Result<JObject<'local>, OcrError> {
    let sig = field(descriptor)?;
    Ok(env
        .get_static_field(class, JNIString::new(name), FieldSignature::from(&sig))?
        .l()?)
}

fn new_object<'local>(
    env: &mut Env<'local>,
    class: &JClass<'_>,
    descriptor: &str,
    args: &[JValue],
) -> Result<JObject<'local>, OcrError> {
    let sig = method(descriptor)?;
    Ok(env.new_object(class, MethodSignature::from(&sig), args)?)
}

fn java_string(env: &Env<'_>, value: JObject<'_>) -> Result<String, OcrError> {
    if value.is_null() {
        return Ok(String::new());
    }
    let string = env.cast_local::<JString>(value)?;
    Ok(string.try_to_string(env)?)
}

fn load<'local>(
    env: &mut Env<'local>,
    application: &JObject<'_>,
    name: &str,
) -> Result<JClass<'local>, OcrError> {
    // why: FindClass on a thread Rust started sees the framework's classes, never the app's.
    let loader = call_object(env, application, "getClassLoader", GET_CLASS_LOADER, &[])?;
    let dotted = env.new_string(name.replace('/', "."))?;
    match call_object(
        env,
        &loader,
        "loadClass",
        LOAD_CLASS,
        &[JValue::Object(&dotted)],
    ) {
        Ok(class) => Ok(env.cast_local::<JClass>(class)?),
        Err(error) => {
            clear(env);
            Err(error)
        }
    }
}

fn bundled_scripts() -> Vec<Script> {
    static BUNDLED: OnceLock<Vec<Script>> = OnceLock::new();
    if let Some(bundled) = BUNDLED.get() {
        return bundled.clone();
    }
    with_env(|env, application| Ok(mlkit::bundled(env, application)))
        .map(|found| BUNDLED.get_or_init(|| found).clone())
        .unwrap_or_default()
}

pub(crate) fn read_content(uri: &str) -> Result<Vec<u8>, OcrError> {
    with_env(|env, application| stream_bytes(env, application, uri)).map_err(|_| io_failed())
}

fn stream_bytes(
    env: &mut Env<'_>,
    application: &JObject<'_>,
    uri: &str,
) -> Result<Vec<u8>, OcrError> {
    let uri_class = system_class(env, "android/net/Uri")?;
    let text = env.new_string(uri)?;
    let parsed = static_object(
        env,
        &uri_class,
        "parse",
        URI_PARSE,
        &[JValue::Object(&text)],
    )?;
    let resolver = call_object(
        env,
        application,
        "getContentResolver",
        GET_CONTENT_RESOLVER,
        &[],
    )?;
    let stream = call_object(
        env,
        &resolver,
        "openInputStream",
        OPEN_INPUT_STREAM,
        &[JValue::Object(&parsed)],
    )?;
    if stream.is_null() {
        return Err(io_failed());
    }
    let answer = drain(env, &stream);
    clear(env);
    let close = method(CLOSE)?;
    let _ = env.call_method(
        &stream,
        JNIString::new("close"),
        MethodSignature::from(&close),
        &[],
    );
    answer
}

fn drain(env: &mut Env<'_>, stream: &JObject<'_>) -> Result<Vec<u8>, OcrError> {
    let buffer = env.new_byte_array(CHUNK)?;
    let mut chunk: Vec<jbyte> = vec![0; CHUNK];
    let mut bytes = Vec::new();
    let read = method(READ)?;
    loop {
        let count = env
            .call_method(
                stream,
                JNIString::new("read"),
                MethodSignature::from(&read),
                &[JValue::Object(&buffer)],
            )?
            .i()?;
        let Ok(count) = usize::try_from(count) else {
            return Ok(bytes);
        };
        let filled = &mut chunk[..count.min(CHUNK)];
        buffer.get_region(env, 0 as jsize, filled)?;
        bytes.extend(filled.iter().map(|&byte| byte as u8));
        if bytes.len() > LARGEST_CONTENT {
            return Err(io_failed());
        }
    }
}

impl Backend for NativeBackend {
    fn supported_languages(&self) -> BackendFuture<'_, Result<Vec<String>, OcrError>> {
        Box::pin(async { Ok(android_languages(&bundled_scripts())) })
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
        match android_route(options, &bundled_scripts())? {
            Route::MlKit(script) => mlkit::start(script, image, done).map(Some),
            Route::Ocrs => {
                crate::platform::ocrs::NativeBackend::new().start_cancellable(image, options, done)
            }
        }
    }

    fn cancel_recognition(&self) {}
}
