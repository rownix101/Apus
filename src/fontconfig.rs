//! Run the same pattern substitution and formatting as fc-match in process.
use fontconfig_sys as fc;
use std::{
    ffi::{CStr, CString},
    ptr,
};

pub(crate) fn query(pattern: &str, format: &CStr) -> Result<String, String> {
    let lib = fc::statics::LIB_RESULT
        .as_ref()
        .map_err(|e| e.to_string())?;
    let name = CString::new(pattern).map_err(|e| e.to_string())?;
    let config = ptr::null_mut(); // Use Fontconfig's shared current configuration.
    // SAFETY: both strings are NUL-terminated and live through the calls.
    // Each query owns its patterns. Release both and copy the formatted
    // string before freeing it with Fontconfig's allocator.
    unsafe {
        if (lib.FcInit)() == 0 {
            return Err("Fontconfig initialization failed".into());
        }
        let request = (lib.FcNameParse)(name.as_ptr().cast());
        if request.is_null() {
            return Err(format!("invalid font pattern {pattern}"));
        }
        if (lib.FcConfigSubstitute)(config, request, fc::FcMatchPattern) == 0 {
            (lib.FcPatternDestroy)(request);
            return Err("Fontconfig substitution failed".into());
        }
        (lib.FcDefaultSubstitute)(request);
        let mut result = fc::FcResultMatch;
        let matched = (lib.FcFontMatch)(config, request, &mut result);
        (lib.FcPatternDestroy)(request);
        if matched.is_null() {
            return Err(format!("no font matched {pattern}"));
        }
        let value = (lib.FcPatternFormat)(matched, format.as_ptr().cast());
        (lib.FcPatternDestroy)(matched);
        if value.is_null() {
            return Err("Fontconfig formatting failed".into());
        }
        let text = CStr::from_ptr(value.cast()).to_string_lossy().into_owned();
        (lib.FcStrFree)(value);
        Ok(text)
    }
}

#[test]
#[ignore = "requires fc-match and installed fonts"]
fn matches_fontconfig_cli() {
    let format = c"%{index} %{file} %{family}";
    for pattern in [
        "monospace",
        "monospace:bold",
        "monospace:lang=zh-cn:charset=4e2d:weight=bold",
        "emoji:charset=1f600",
        "ApusMissingFamily",
    ] {
        let reference = std::process::Command::new("fc-match")
            .args(["-f", format.to_str().unwrap(), "--", pattern])
            .output()
            .unwrap();
        assert!(reference.status.success());
        assert_eq!(
            query(pattern, format).unwrap().as_bytes(),
            reference.stdout,
            "{pattern}"
        );
    }
}
