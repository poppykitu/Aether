pub mod caps;
pub mod input;
pub mod session;
pub mod signaling;

pub use caps::build_android_caps_json;

use jni::objects::JString;
use jni::JNIEnv;

pub(crate) fn jstr(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s)
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_default()
}
