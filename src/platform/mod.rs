#[cfg(target_os = "android")]
mod android;
#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(any(target_os = "linux", target_os = "android", target_arch = "wasm32"))]
pub(crate) mod ocrs;
#[cfg(any(
    target_vendor = "apple",
    target_os = "android",
    target_os = "windows",
    target_os = "linux",
    target_arch = "wasm32"
))]
mod stop;
#[cfg(not(any(
    target_vendor = "apple",
    target_os = "android",
    target_os = "windows",
    target_os = "linux",
    target_arch = "wasm32"
)))]
mod unsupported;
#[cfg(target_os = "windows")]
mod windows;

use std::sync::Arc;

use crate::backend::Backend;

#[cfg(target_os = "android")]
pub(crate) use android::read_content;
#[cfg(any(
    target_vendor = "apple",
    target_os = "android",
    target_os = "windows",
    target_os = "linux",
    target_arch = "wasm32"
))]
pub(crate) use stop::Stop;
#[cfg(any(
    target_vendor = "apple",
    target_os = "android",
    target_os = "windows",
    target_os = "linux"
))]
pub(crate) use stop::run_bounded;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) const ENGINE_LIMIT: std::time::Duration = std::time::Duration::from_secs(300);

pub(crate) fn default_backend() -> Arc<dyn Backend> {
    #[cfg(any(target_os = "linux", target_arch = "wasm32"))]
    let backend = self::ocrs::NativeBackend::new();
    #[cfg(target_vendor = "apple")]
    let backend = self::apple::NativeBackend;
    #[cfg(target_os = "android")]
    let backend = self::android::NativeBackend;
    #[cfg(target_os = "windows")]
    let backend = self::windows::NativeBackend;
    #[cfg(not(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "windows",
        target_os = "linux",
        target_arch = "wasm32"
    )))]
    let backend = self::unsupported::NativeBackend;
    Arc::new(backend)
}
