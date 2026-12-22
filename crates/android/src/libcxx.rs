//! A C++ runtime function the Android build tools do not have yet.
//!
//! Slint's 64-bit Skia comes prebuilt with a newer NDK, whose libc++ moved the
//! hash of `std::string` out of its headers and into the library. The applications
//! link the libc++ of NDK 26, which lacks it, and Android refuses to load a
//! library with a missing function: the application would crash on every start.
//! Remove this once the applications build with an NDK that has it.
use std::ffi::c_void;
use std::hash::Hasher;

/// `std::__ndk1::__hash_memory(void const*, unsigned long)`. Its value only has
/// to be the same for the same bytes while the application runs.
///
/// # Safety
/// `data` must be valid for reading `length` bytes.
#[cfg_attr(
    all(target_os = "android", target_pointer_width = "64"),
    unsafe(no_mangle)
)]
#[allow(non_snake_case)]
pub unsafe extern "C" fn _ZNSt6__ndk113__hash_memoryEPKvm(
    data: *const c_void,
    length: usize,
) -> usize {
    let bytes = if length == 0 {
        &[]
    } else {
        // SAFETY: promised by the caller; an empty range may come with null.
        unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) }
    };
    // Not `RandomState`: it must not change between calls.
    let mut hasher = std::hash::DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_bytes_hash_alike_and_null_is_empty() {
        let hash = |bytes: &[u8]| unsafe {
            _ZNSt6__ndk113__hash_memoryEPKvm(bytes.as_ptr().cast(), bytes.len())
        };
        assert_eq!(hash(b"Roboto"), hash(&b"Roboto".to_vec()));
        assert_ne!(hash(b"Roboto"), hash(b"Roboto Bold"));
        let null = unsafe { _ZNSt6__ndk113__hash_memoryEPKvm(std::ptr::null(), 0) };
        assert_eq!(null, hash(b""));
    }
}
