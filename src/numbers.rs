use crate::win32::os_error;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LCMapStringW(
        locale: u32,
        flags: u32,
        source: *const u16,
        source_len: i32,
        destination: *mut u16,
        destination_len: i32,
    ) -> i32;
}

pub fn normalize(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.chars().count() > 128 || raw.len() > 512 {
        return Err(
            "NUMBER_LENGTH: номер должен содержать 1–128 символов и не более 512 байт UTF-8"
                .to_string(),
        );
    }
    if raw.chars().any(char::is_control) {
        return Err("NUMBER_CONTROL: управляющий символ в номере запрещён".to_string());
    }
    let filtered: Vec<u16> = raw
        .encode_utf16()
        .filter(|unit| *unit != 0x20 && *unit != 0x2d)
        .collect();
    if filtered.is_empty() {
        return Err("NUMBER_EMPTY: номер пуст после parts-number-v1".to_string());
    }
    let source_len = i32::try_from(filtered.len()).map_err(|_| "NUMBER_LENGTH".to_string())?;
    let required = unsafe {
        LCMapStringW(
            0x007f,
            0x100,
            filtered.as_ptr(),
            source_len,
            std::ptr::null_mut(),
            0,
        )
    };
    if required <= 0 {
        return Err(os_error("LCMapStringW(size)"));
    }
    let mut output = vec![0u16; required as usize];
    let written = unsafe {
        LCMapStringW(
            0x007f,
            0x100,
            filtered.as_ptr(),
            source_len,
            output.as_mut_ptr(),
            required,
        )
    };
    if written != required {
        return Err(os_error("LCMapStringW"));
    }
    String::from_utf16(&output).map_err(|_| {
        "NORMALIZATION_UNICODE: LCMapStringW вернул неверную UTF-16 строку".to_string()
    })
}

pub fn needs_warning(raw: &str) -> bool {
    let cyrillic = raw
        .chars()
        .any(|value| ('\u{0400}'..='\u{04ff}').contains(&value));
    let latin = raw.chars().any(|value| value.is_ascii_alphabetic());
    (cyrillic && latin)
        || raw.chars().any(|value| {
            (value.is_whitespace() && value != ' ')
                || (value != '-' && matches!(value, '\u{2010}'..='\u{2015}'))
        })
}
