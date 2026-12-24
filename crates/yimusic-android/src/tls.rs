use jni::objects::{JClass, JObject};
use jni::EnvUnowned;

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_yimusic_mobile_core_Tls_init<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    context: JObject<'local>,
) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}
