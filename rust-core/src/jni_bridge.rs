use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;

use crate::jni_sys::{
    jboolean, jclass, jfloat, jint, jstring, jstring_to_string, str_to_jstring, with_jstring_str,
    JNIEnv, JNI_FALSE, JNI_TRUE,
};
use crate::orientation::OrientationController;
use crate::policy::{classify_navigation, should_block_subresource};
use crate::speed::{read_config_file, write_config_atomic, SpeedState};

const CONTROLLER_JS: &str = include_str!("speed_controller.js");

pub struct AppCore {
    pub speed: SpeedState,
    pub orientation: OrientationController,
    pub config_path: String,
}

impl AppCore {
    fn new() -> Self {
        Self {
            speed: SpeedState::default(),
            orientation: OrientationController::new(),
            config_path: String::new(),
        }
    }
}

enum SaveMsg {
    Save {
        path: String,
        rate: f32,
        ad_boost: bool,
    },
    Flush(Sender<()>),
}

fn save_tx() -> Option<&'static Sender<SaveMsg>> {
    static TX: OnceLock<Option<Sender<SaveMsg>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<SaveMsg>();
        let spawned = thread::Builder::new()
            .name("ytsb-cfg-writer".to_string())
            .spawn(move || {
                while let Ok(msg) = rx.recv() {
                    let mut latest: Option<(String, f32, bool)> = None;
                    let mut flushers: Vec<Sender<()>> = Vec::new();
                    match msg {
                        SaveMsg::Save {
                            path,
                            rate,
                            ad_boost,
                        } => latest = Some((path, rate, ad_boost)),
                        SaveMsg::Flush(done) => flushers.push(done),
                    }
                    // Coalesce burst updates so rapid button taps perform only one disk write.
                    while let Ok(newer) = rx.try_recv() {
                        match newer {
                            SaveMsg::Save {
                                path,
                                rate,
                                ad_boost,
                            } => latest = Some((path, rate, ad_boost)),
                            SaveMsg::Flush(done) => flushers.push(done),
                        }
                    }
                    if let Some((path, rate, ad_boost)) = latest {
                        write_config_atomic(&path, rate, ad_boost);
                    }
                    for done in flushers {
                        let _ = done.send(());
                    }
                }
            });
        if spawned.is_ok() {
            Some(tx)
        } else {
            None
        }
    })
    .as_ref()
}

fn enqueue_save(path: String, rate: f32, ad_boost: bool) {
    if path.is_empty() {
        return;
    }
    if let Some(tx) = save_tx() {
        if tx
            .send(SaveMsg::Save {
                path: path.clone(),
                rate,
                ad_boost,
            })
            .is_ok()
        {
            return;
        }
    }
    // Fallback to synchronous write if background writer thread could not be spawned or exited.
    write_config_atomic(&path, rate, ad_boost);
}

fn flush_config_sync() {
    if let Some(tx) = save_tx() {
        let (done_tx, done_rx) = mpsc::channel::<()>();
        if tx.send(SaveMsg::Flush(done_tx)).is_ok() {
            let _ = done_rx.recv();
            return;
        }
    }
    let snapshot = with_core(|c| {
        let (rate, ad_boost) = c.speed.snapshot_config();
        (c.config_path.clone(), rate, ad_boost)
    });
    if !snapshot.0.is_empty() {
        write_config_atomic(&snapshot.0, snapshot.1, snapshot.2);
    }
}

fn core() -> &'static Mutex<AppCore> {
    static CORE: OnceLock<Mutex<AppCore>> = OnceLock::new();
    CORE.get_or_init(|| Mutex::new(AppCore::new()))
}

fn with_core<R>(f: impl FnOnce(&mut AppCore) -> R) -> R {
    let mut guard = core().lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeInit(
    env: JNIEnv,
    _cls: jclass,
    config_path: jstring,
) {
    let path = jstring_to_string(env, config_path);
    // Perform disk read outside the global mutex.
    let loaded = if path.is_empty() {
        None
    } else {
        read_config_file(&path)
    };
    with_core(|c| {
        c.config_path = path;
        c.speed.ad_detected = false;
        if let Some((rate, ad_boost)) = loaded {
            c.speed.user_rate = rate;
            c.speed.ad_boost_enabled = ad_boost;
        } else {
            c.speed.user_rate = crate::speed::DEFAULT_RATE;
            c.speed.ad_boost_enabled = true;
        }
    });
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeDispatchSpeed(
    _env: JNIEnv,
    _cls: jclass,
    cmd: jint,
) -> jfloat {
    let (user_rate, ad_boost, path) = with_core(|c| {
        let _ = c.speed.dispatch(cmd);
        let (sr, sa) = c.speed.snapshot_config();
        (sr, sa, c.config_path.clone())
    });
    enqueue_save(path, user_rate, ad_boost);
    user_rate
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeFlushConfig(
    _env: JNIEnv,
    _cls: jclass,
) {
    flush_config_sync();
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeSetRate(
    _env: JNIEnv,
    _cls: jclass,
    rate: jfloat,
) -> jfloat {
    let (r, ad_boost, path) = with_core(|c| {
        let r = c.speed.set_rate(rate);
        (r, c.speed.ad_boost_enabled, c.config_path.clone())
    });
    enqueue_save(path, r, ad_boost);
    r
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeGetUserRate(
    _env: JNIEnv,
    _cls: jclass,
) -> jfloat {
    with_core(|c| c.speed.user_rate)
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeGetEffectiveRate(
    _env: JNIEnv,
    _cls: jclass,
) -> jfloat {
    with_core(|c| c.speed.effective_rate())
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeIsAdBoostEnabled(
    _env: JNIEnv,
    _cls: jclass,
) -> jboolean {
    with_core(|c| if c.speed.ad_boost_enabled { JNI_TRUE } else { JNI_FALSE })
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeIsAdDetected(
    _env: JNIEnv,
    _cls: jclass,
) -> jboolean {
    with_core(|c| if c.speed.ad_detected { JNI_TRUE } else { JNI_FALSE })
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeUpdateWebState(
    _env: JNIEnv,
    _cls: jclass,
    is_ad: jboolean,
) -> jfloat {
    with_core(|c| {
        c.speed.ad_detected = is_ad != JNI_FALSE;
        c.speed.effective_rate()
    })
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeClassifyUrl(
    env: JNIEnv,
    _cls: jclass,
    url: jstring,
) -> jint {
    with_jstring_str(env, url, classify_navigation)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeShouldBlockSubresource(
    env: JNIEnv,
    _cls: jclass,
    url: jstring,
) -> jboolean {
    if with_jstring_str(env, url, should_block_subresource) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeGetControllerScript(
    env: JNIEnv,
    _cls: jclass,
) -> jstring {
    str_to_jstring(env, CONTROLLER_JS)
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeOnCreate(
    _env: JNIEnv,
    _cls: jclass,
) -> jint {
    with_core(|c| {
        c.speed.ad_detected = false;
        c.orientation.on_create()
    })
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeOnNewIntent(
    _env: JNIEnv,
    _cls: jclass,
) -> jint {
    with_core(|c| {
        c.speed.ad_detected = false;
        c.orientation.on_new_intent()
    })
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeOnResume(
    _env: JNIEnv,
    _cls: jclass,
) -> jint {
    with_core(|c| c.orientation.on_resume())
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeOnStop(
    _env: JNIEnv,
    _cls: jclass,
    is_changing_configs: jboolean,
) -> jboolean {
    with_core(|c| {
        if c.orientation.on_stop(is_changing_configs != JNI_FALSE) {
            JNI_TRUE
        } else {
            JNI_FALSE
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeOnPageStarted(
    env: JNIEnv,
    _cls: jclass,
    url: jstring,
) -> jboolean {
    let exit_fs = with_jstring_str(env, url, |s| {
        with_core(|c| {
            c.speed.ad_detected = false;
            c.orientation.on_page_started(s)
        })
    });
    if exit_fs { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeOnSpaNavigation(
    env: JNIEnv,
    _cls: jclass,
    url: jstring,
) -> jboolean {
    let exit_fs = with_jstring_str(env, url, |s| {
        with_core(|c| {
            if !crate::policy::is_youtube_video_url(s) {
                c.speed.ad_detected = false;
            }
            c.orientation.on_spa_navigation(s)
        })
    });
    if exit_fs { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeEnterFullscreen(
    _env: JNIEnv,
    _cls: jclass,
    is_faux: jboolean,
) -> jint {
    with_core(|c| {
        if is_faux != JNI_FALSE {
            c.orientation.enter_faux_fullscreen()
        } else {
            c.orientation.enter_custom_fullscreen()
        }
    })
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeExitFullscreen(
    _env: JNIEnv,
    _cls: jclass,
) -> jint {
    with_core(|c| c.orientation.exit_fullscreen())
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeIsFullscreen(
    _env: JNIEnv,
    _cls: jclass,
) -> jboolean {
    with_core(|c| if c.orientation.is_fullscreen() { JNI_TRUE } else { JNI_FALSE })
}

#[no_mangle]
pub extern "C" fn Java_com_example_ytspeedboost_NativeCore_nativeIsFauxFullscreen(
    _env: JNIEnv,
    _cls: jclass,
) -> jboolean {
    with_core(|c| if c.orientation.is_faux_fullscreen() { JNI_TRUE } else { JNI_FALSE })
}
