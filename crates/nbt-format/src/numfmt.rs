//! .NET Framework compatible number parsing and formatting.
//!
//! NBTExplorer targets .NET Framework 2.0 semantics:
//!
//! * `float.ToString()` / `double.ToString()` use the general format with 7 /
//!   15 significant digits (trailing zeros removed, scientific notation when
//!   the decimal exponent is less than -4 or at least the precision).
//! * `float.TryParse` / `double.TryParse` accept leading/trailing whitespace,
//!   an optional sign, decimal point with nothing on one side, exponent and
//!   thousands separators; overflow fails instead of yielding infinity.
//! * `byte.TryParse` / `int.TryParse` etc. accept leading/trailing whitespace
//!   and an optional sign, and fail on overflow.
//!
//! (Modern .NET/Mono switched to shortest round-trip formatting; the legacy
//! general format is reproduced here because that is what the shipped Windows
//! build displays and writes to JSON.)

/// `float.ToString()` — general format, 7 significant digits.
pub fn format_g_f32(value: f32) -> String {
    format_g(value as f64, 7, value.is_sign_negative())
}

/// `double.ToString()` — general format, 15 significant digits.
pub fn format_g_f64(value: f64) -> String {
    format_g(value, 15, value.is_sign_negative())
}

fn format_g(value: f64, precision: usize, negative_zero_sign: bool) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if value == 0.0 {
        // .NET Framework prints "0" for both zeros (negative zero keeps no sign).
        let _ = negative_zero_sign;
        return "0".to_string();
    }

    let negative = value < 0.0;
    let magnitude = value.abs();

    // Round to `precision` significant digits: "d.dddddde[-]x".
    let sci = format!("{:.*e}", precision.saturating_sub(1), magnitude);
    let (mantissa, exp_text) = sci.split_once('e').expect("LowerExp always has 'e'");
    let exponent: i32 = exp_text.parse().expect("valid exponent");

    let mut digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }

    let mut out = String::new();
    if negative {
        out.push('-');
    }

    if exponent < -4 || exponent >= precision as i32 {
        // Scientific notation: d[.ddd]E±xx (at least two exponent digits).
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('E');
        out.push(if exponent < 0 { '-' } else { '+' });
        let abs = exponent.unsigned_abs();
        let text = abs.to_string();
        if text.len() < 2 {
            out.push('0');
        }
        out.push_str(&text);
    } else if exponent >= 0 {
        let int_len = (exponent + 1) as usize;
        if digits.len() <= int_len {
            out.push_str(&digits);
            for _ in digits.len()..int_len {
                out.push('0');
            }
        } else {
            out.push_str(&digits[..int_len]);
            out.push('.');
            out.push_str(&digits[int_len..]);
        }
    } else {
        out.push_str("0.");
        for _ in 0..(-exponent - 1) {
            out.push('0');
        }
        out.push_str(&digits);
    }

    out
}

/// Normalize a numeric string the way .NET's `NumberStyles.Float |
/// NumberStyles.AllowThousands` parser understands it, returning something
/// Rust's `f64` parser accepts.
fn normalize_dotnet_float(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "nan" | "+nan" | "-nan" => return Some("NaN".to_string()),
        "infinity" | "+infinity" | "inf" | "+inf" => return Some("inf".to_string()),
        "-infinity" | "-inf" => return Some("-inf".to_string()),
        _ => {}
    }

    // Thousands separators are only valid between digits.
    let chars: Vec<char> = trimmed.chars().collect();
    let mut cleaned = String::with_capacity(trimmed.len());
    for (i, ch) in chars.iter().copied().enumerate() {
        if ch == ',' {
            let prev_digit = i > 0 && chars[i - 1].is_ascii_digit();
            let next_digit = i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
            if !(prev_digit && next_digit) {
                return None;
            }
        } else {
            cleaned.push(ch);
        }
    }

    // Split off the exponent (at most one 'e'/'E').
    let exp_pos = cleaned.find(['e', 'E']);
    let (mantissa, exponent) = match exp_pos {
        Some(pos) => (&cleaned[..pos], Some(&cleaned[pos + 1..])),
        None => (cleaned.as_str(), None),
    };

    if let Some(exp) = exponent {
        let exp = exp.strip_prefix(['+', '-']).unwrap_or(exp);
        if exp.is_empty() || !exp.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
    }

    // Mantissa: optional sign, digits, optional single '.'.
    let (sign, body) = match mantissa.as_bytes().first() {
        Some(b'+') => ("", &mantissa[1..]),
        Some(b'-') => ("-", &mantissa[1..]),
        _ => ("", mantissa),
    };
    if body.is_empty() {
        return None;
    }
    let mut dot_count = 0;
    let mut digit_count = 0;
    for ch in body.chars() {
        match ch {
            '.' => dot_count += 1,
            d if d.is_ascii_digit() => digit_count += 1,
            _ => return None,
        }
    }
    if dot_count > 1 || digit_count == 0 {
        return None;
    }

    let mut body = body.to_string();
    if body.starts_with('.') {
        body.insert(0, '0');
    }
    if body.ends_with('.') {
        body.push('0');
    }

    let mut out = String::new();
    out.push_str(sign);
    out.push_str(&body);
    if let Some(exp) = exponent {
        out.push('e');
        out.push_str(exp);
    }
    Some(out)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FloatParseError {
    Format,
    Overflow,
}

/// Parses like .NET's `double.Parse`, distinguishing format errors from range
/// errors (the dialogs show different messages).
pub fn parse_f64_checked(value: &str) -> Result<f64, FloatParseError> {
    let normalized = normalize_dotnet_float(value).ok_or(FloatParseError::Format)?;
    let parsed: f64 = normalized.parse().map_err(|_| FloatParseError::Format)?;
    // .NET reports overflow as an exception, it does not return infinity.
    if parsed.is_infinite() && !normalized.contains("inf") {
        return Err(FloatParseError::Overflow);
    }
    Ok(parsed)
}

/// `float.TryParse` semantics with overflow distinguished from bad syntax.
pub fn parse_f32_checked(value: &str) -> Result<f32, FloatParseError> {
    let parsed = parse_f64_checked(value)?;
    let narrowed = parsed as f32;
    if narrowed.is_infinite() && !parsed.is_infinite() {
        return Err(FloatParseError::Overflow);
    }
    Ok(narrowed)
}

/// `double.TryParse(value, out result)`
pub fn parse_f64(value: &str) -> Option<f64> {
    parse_f64_checked(value).ok()
}

/// `float.TryParse(value, out result)`
pub fn parse_f32(value: &str) -> Option<f32> {
    parse_f32_checked(value).ok()
}

/// `long.TryParse(value, out result)`
pub fn parse_i64(value: &str) -> Option<i64> {
    value.trim().parse::<i64>().ok()
}

/// `int.TryParse(value, out result)`
pub fn parse_i32(value: &str) -> Option<i32> {
    value.trim().parse::<i32>().ok()
}

/// `short.TryParse(value, out result)`
pub fn parse_i16(value: &str) -> Option<i16> {
    value.trim().parse::<i16>().ok()
}

/// `byte.TryParse(value, out result)`
pub fn parse_u8(value: &str) -> Option<u8> {
    let text = value.trim();
    // .NET's unsigned parser accepts a leading sign, but the magnitude must be
    // representable (so "-0" is accepted and "-1" is not).
    if let Some(rest) = text.strip_prefix('-') {
        if rest.chars().all(|c| c == '0') && !rest.is_empty() {
            return Some(0);
        }
        return None;
    }
    text.parse::<u8>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_g7() {
        assert_eq!(format_g_f32(1.0), "1");
        assert_eq!(format_g_f32(1.5), "1.5");
        assert_eq!(format_g_f32(1.0 / 3.0), "0.3333333");
        assert_eq!(format_g_f32(12345678.0), "1.234568E+07");
        assert_eq!(format_g_f32(0.0001), "0.0001");
        assert_eq!(format_g_f32(0.00001), "1E-05");
        assert_eq!(format_g_f32(-0.5), "-0.5");
        assert_eq!(format_g_f32(100.0), "100");
    }

    #[test]
    fn double_g15() {
        assert_eq!(format_g_f64(1.0 / 3.0), "0.333333333333333");
        assert_eq!(format_g_f64(123456789012345.0), "123456789012345");
        assert_eq!(format_g_f64(1234567890123456.0), "1.23456789012346E+15");
        assert_eq!(format_g_f64(1e20), "1E+20");
        assert_eq!(format_g_f64(1e-5), "1E-05");
        assert_eq!(format_g_f64(0.1), "0.1");
        assert_eq!(format_g_f64(0.0), "0");
    }

    #[test]
    fn parse_float_forms() {
        assert_eq!(parse_f64("  1.5  "), Some(1.5));
        assert_eq!(parse_f64(".5"), Some(0.5));
        assert_eq!(parse_f64("5."), Some(5.0));
        assert_eq!(parse_f64("1,234.5"), Some(1234.5));
        assert_eq!(parse_f64("1e3"), Some(1000.0));
        assert_eq!(parse_f64("1E-3"), Some(0.001));
        assert_eq!(parse_f64("1e400"), None);
        assert_eq!(parse_f64("abc"), None);
        assert_eq!(parse_f64("1.2.3"), None);
        assert_eq!(parse_f64("1,,2"), None);
        assert_eq!(parse_f64("NaN").map(|v| v.is_nan()), Some(true));
        assert_eq!(parse_f64("Infinity"), Some(f64::INFINITY));
        assert_eq!(parse_f64("-infinity"), Some(f64::NEG_INFINITY));
    }

    #[test]
    fn parse_f32_overflow() {
        assert_eq!(parse_f32("3.5e38"), None);
        assert_eq!(parse_f32("3.4e38").is_some(), true);
    }

    #[test]
    fn parse_integers() {
        assert_eq!(parse_i32(" -12 "), Some(-12));
        assert_eq!(parse_i32("+12"), Some(12));
        assert_eq!(parse_i32("2147483648"), None);
        assert_eq!(parse_u8("255"), Some(255));
        assert_eq!(parse_u8("256"), None);
        assert_eq!(parse_u8("-1"), None);
        assert_eq!(parse_u8("-0"), Some(0));
    }
}
