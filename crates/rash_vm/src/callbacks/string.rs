use ecow::EcoString;

declare_module!(
    "string.rs",
    5,
    contains,
    letter_unicode,
    letter_ascii,
    join,
    len_unicode,
    len_ascii
);

pub unsafe extern "C" fn contains(string: *mut EcoString, substring: *mut EcoString) -> i64 {
    let contains = {
        let string = unsafe { &*string }.to_lowercase();
        let substring = unsafe { &*substring }.to_lowercase();

        string.contains(&*substring)
    };
    unsafe {
        std::ptr::drop_in_place(string);
        std::ptr::drop_in_place(substring);
    }
    i64::from(contains)
}

pub unsafe extern "C" fn letter_unicode(string: *mut EcoString, index: f64, out: *mut EcoString) {
    let string = unsafe { string.read() };
    let letter = get_char_at_index(index, &string);

    let mut output = EcoString::new();
    if let Some(letter) = letter {
        output.push(letter);
    }
    drop(string);

    unsafe {
        out.write(output);
    }
}

/// Get character at index of a string, respecting UTF-16 behaviour
fn get_char_at_index(index: f64, string: &str) -> Option<char> {
    if index < 1.0 {
        return None;
    }
    let index = index as usize - 1;

    // Scratch encodes strings in UTF-16, so we have to convert it.
    // This HAS to be done for a fully correct implementation.
    string
        .encode_utf16()
        .nth(index)
        .map(|n| char::from_u32(u32::from(n)).unwrap_or('\u{FFFD}'))
    // For example, the emoji "💀" is 4 "chars" in rust string,
    // but 2 chars in UTF-16 Scratch string.
}

pub unsafe extern "C" fn letter_ascii(string: *mut EcoString, index: f64, out: *mut EcoString) {
    let string = unsafe { string.read() };
    let output = if index < 1.0 {
        EcoString::new()
    } else {
        let index = index as usize - 1;
        if string.len() <= index {
            EcoString::new()
        } else {
            EcoString::inline(&string[index..index + 1])
        }
    };
    drop(string);

    unsafe {
        out.write(output);
    }
}

/// Callback from JIT code to join two strings
pub unsafe extern "C" fn join(a: *mut EcoString, b: *mut EcoString, out: *mut EcoString) {
    // TODO: verify the safety of this
    let mut a = unsafe { a.read() };
    let b_ref = unsafe { &*b };

    a.push_str(b_ref);
    unsafe {
        out.write(a);
        std::ptr::drop_in_place(b);
    }
}

/// Callback from JIT code to get the length of a unicode string
pub unsafe extern "C" fn len_unicode(s: *mut EcoString) -> usize {
    let string = unsafe { &*s };
    // Scratch stores Strings in UTF-16 (unlike rust).
    // For example, skull emoji ("💀") is 4 chars in rust,
    // but 2 chars in Scratch.
    // So a conversion is needed.
    let len = string.encode_utf16().count();
    unsafe {
        std::ptr::drop_in_place(s);
    }
    len
}

/// Callback from JIT code to get the length of a string we know is ASCII (at compile time)
pub unsafe extern "C" fn len_ascii(s: *mut EcoString) -> usize {
    let string = unsafe { &*s };
    let len = string.len();
    unsafe {
        std::ptr::drop_in_place(s);
    }
    len
}
