//! Regression tests for the Linux glibc/C23 compatibility symbols.
//!
//! On glibc >= 2.38, `_GNU_SOURCE` redirects `strtoul` and friends to the
//! `__isoc23_*` symbols. The compatibility shim must forward to the classic
//! libc entry points without recursively calling itself (which crashed the
//! default build at startup).

#![cfg(target_os = "linux")]

use std::ffi::{CString, c_char, c_int, c_long, c_longlong, c_ulong, c_ulonglong};

// glibc's global locale sentinel; `strto*_l` accepts it without allocating.
const GLOBAL_LOCALE: *mut std::ffi::c_void = -1isize as *mut std::ffi::c_void;

unsafe extern "C" {
    fn __isoc23_strtol(nptr: *const c_char, endptr: *mut *mut c_char, base: c_int) -> c_long;
    fn __isoc23_strtoul(nptr: *const c_char, endptr: *mut *mut c_char, base: c_int) -> c_ulong;
    fn __isoc23_strtoll(nptr: *const c_char, endptr: *mut *mut c_char, base: c_int)
        -> c_longlong;
    fn __isoc23_strtoull(nptr: *const c_char, endptr: *mut *mut c_char, base: c_int)
        -> c_ulonglong;
    fn __isoc23_strtoll_l(
        nptr: *const c_char,
        endptr: *mut *mut c_char,
        base: c_int,
        locale: *mut std::ffi::c_void,
    ) -> c_longlong;
    fn __isoc23_strtoull_l(
        nptr: *const c_char,
        endptr: *mut *mut c_char,
        base: c_int,
        locale: *mut std::ffi::c_void,
    ) -> c_ulonglong;
}

#[test]
fn compat_isoc23_numeric_wrappers_terminate_and_parse() {
    let input = CString::new("95 trailing").unwrap();
    unsafe {
        let mut end: *mut c_char = std::ptr::null_mut();
        assert_eq!(__isoc23_strtol(input.as_ptr(), &mut end, 10), 95);
        assert_eq!(end.offset_from(input.as_ptr()), 2);

        let mut end: *mut c_char = std::ptr::null_mut();
        assert_eq!(__isoc23_strtoul(input.as_ptr(), &mut end, 10), 95);
        assert_eq!(end.offset_from(input.as_ptr()), 2);

        let mut end: *mut c_char = std::ptr::null_mut();
        assert_eq!(__isoc23_strtoll(input.as_ptr(), &mut end, 10), 95);
        assert_eq!(end.offset_from(input.as_ptr()), 2);

        let mut end: *mut c_char = std::ptr::null_mut();
        assert_eq!(__isoc23_strtoull(input.as_ptr(), &mut end, 10), 95);
        assert_eq!(end.offset_from(input.as_ptr()), 2);

        let mut end: *mut c_char = std::ptr::null_mut();
        assert_eq!(
            __isoc23_strtoll_l(input.as_ptr(), &mut end, 10, GLOBAL_LOCALE),
            95
        );
        assert_eq!(end.offset_from(input.as_ptr()), 2);

        let mut end: *mut c_char = std::ptr::null_mut();
        assert_eq!(
            __isoc23_strtoull_l(input.as_ptr(), &mut end, 10, GLOBAL_LOCALE),
            95
        );
        assert_eq!(end.offset_from(input.as_ptr()), 2);
    }
}

#[test]
fn compat_isoc23_handles_base_prefix_and_negative_values() {
    let input = CString::new("0x2a").unwrap();
    let mut end: *mut c_char = std::ptr::null_mut();
    unsafe {
        assert_eq!(__isoc23_strtoul(input.as_ptr(), &mut end, 0), 42);
        assert_eq!(end.offset_from(input.as_ptr()), 4);
    }
    let input = CString::new("-17").unwrap();
    let mut end: *mut c_char = std::ptr::null_mut();
    unsafe {
        assert_eq!(__isoc23_strtol(input.as_ptr(), &mut end, 10), -17);
        assert_eq!(end.offset_from(input.as_ptr()), 3);
    }
}
