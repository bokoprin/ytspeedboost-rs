#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{c_char, c_void};

pub type jboolean = u8;
pub type jint = i32;
pub type jfloat = f32;
pub type jsize = jint;
pub type jobject = *mut c_void;
pub type jclass = jobject;
pub type jstring = jobject;

pub const JNI_FALSE: jboolean = 0;
pub const JNI_TRUE: jboolean = 1;

#[repr(C)]
pub struct JNIEnv_ {
    pub functions: *const JNINativeInterface_,
}

pub type JNIEnv = *mut JNIEnv_;

// Subset of JNINativeInterface_ matching exact JNI 1.6+ vtable slot offsets (slots 0..=170).
#[repr(C)]
pub struct JNINativeInterface_ {
    pub reserved0: *const c_void, // 0
    pub reserved1: *const c_void, // 1
    pub reserved2: *const c_void, // 2
    pub reserved3: *const c_void, // 3
    pub _pad_4_166: [*const c_void; 163],
    pub NewStringUTF: unsafe extern "C" fn(env: JNIEnv, bytes: *const c_char) -> jstring, // 167
    pub GetStringUTFLength: unsafe extern "C" fn(env: JNIEnv, string: jstring) -> jsize, // 168
    pub GetStringUTFChars:
        unsafe extern "C" fn(env: JNIEnv, string: jstring, isCopy: *mut jboolean) -> *const c_char, // 169
    pub ReleaseStringUTFChars:
        unsafe extern "C" fn(env: JNIEnv, string: jstring, utf: *const c_char), // 170
}

/// Decodes Modified UTF-8 (CESU-8 + overlong NUL 0xC0 0x80) into standard UTF-8.
pub fn decode_mutf8(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 < 0x80 {
            units.push(b0 as u16);
            i += 1;
        } else if (b0 & 0xE0) == 0xC0 && i + 1 < bytes.len() {
            let b1 = bytes[i + 1];
            let unit = (((b0 & 0x1F) as u16) << 6) | ((b1 & 0x3F) as u16);
            units.push(unit);
            i += 2;
        } else if (b0 & 0xF0) == 0xE0 && i + 2 < bytes.len() {
            let b1 = bytes[i + 1];
            let b2 = bytes[i + 2];
            let unit = (((b0 & 0x0F) as u16) << 12)
                | (((b1 & 0x3F) as u16) << 6)
                | ((b2 & 0x3F) as u16);
            units.push(unit);
            i += 3;
        } else {
            units.push(0xFFFD);
            i += 1;
        }
    }
    String::from_utf16_lossy(&units)
}

/// Encodes standard UTF-8 into NUL-terminated Modified UTF-8 for JNI NewStringUTF.
pub fn encode_mutf8(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + 1);
    for unit in s.encode_utf16() {
        if unit >= 0x0001 && unit <= 0x007F {
            out.push(unit as u8);
        } else if unit <= 0x07FF {
            out.push(0xC0 | ((unit >> 6) as u8 & 0x1F));
            out.push(0x80 | (unit as u8 & 0x3F));
        } else {
            out.push(0xE0 | ((unit >> 12) as u8 & 0x0F));
            out.push(0x80 | ((unit >> 6) as u8 & 0x3F));
            out.push(0x80 | (unit as u8 & 0x3F));
        }
    }
    out.push(0);
    out
}

/// Borrows a JNI string without heap allocation when valid standard UTF-8 (fast path for hot calls),
/// falling back to Modified UTF-8 decoding only when needed.
pub unsafe fn with_jstring_str<R>(env: JNIEnv, s: jstring, f: impl FnOnce(&str) -> R) -> R {
    if env.is_null() || s.is_null() {
        return f("");
    }
    let funcs = (*env).functions;
    if funcs.is_null() {
        return f("");
    }
    let len = ((*funcs).GetStringUTFLength)(env, s);
    if len <= 0 {
        return f("");
    }
    let ptr = ((*funcs).GetStringUTFChars)(env, s, std::ptr::null_mut());
    if ptr.is_null() {
        return f("");
    }
    let slice = std::slice::from_raw_parts(ptr as *const u8, len as usize);
    let result = if !slice.contains(&0xC0) {
        if let Ok(valid) = std::str::from_utf8(slice) {
            f(valid)
        } else {
            let decoded = decode_mutf8(slice);
            f(&decoded)
        }
    } else {
        let decoded = decode_mutf8(slice);
        f(&decoded)
    };
    ((*funcs).ReleaseStringUTFChars)(env, s, ptr);
    result
}

pub unsafe fn jstring_to_string(env: JNIEnv, s: jstring) -> String {
    with_jstring_str(env, s, |st| st.to_owned())
}

pub unsafe fn str_to_jstring(env: JNIEnv, s: &str) -> jstring {
    if env.is_null() {
        return std::ptr::null_mut();
    }
    let funcs = (*env).functions;
    if funcs.is_null() {
        return std::ptr::null_mut();
    }
    if s.is_ascii() && !s.as_bytes().contains(&0) {
        let mut bytes = Vec::with_capacity(s.len() + 1);
        bytes.extend_from_slice(s.as_bytes());
        bytes.push(0);
        return ((*funcs).NewStringUTF)(env, bytes.as_ptr() as *const c_char);
    }
    let bytes = encode_mutf8(s);
    ((*funcs).NewStringUTF)(env, bytes.as_ptr() as *const c_char)
}
