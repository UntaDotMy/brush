//! Bytes that are not UTF-8, carried in the shell's `String`s.
//!
//! A word, a variable's value or a command's output can hold bytes that are
//! not UTF-8, as in bash; the shell's text is `String`. So each such byte
//! (0x80 to 0xFF) travels as a stand-in character, U+10FE80 to U+10FEFF
//! (plane 16 private use, no noncharacters), and turns back into the byte
//! where text leaves the shell as bytes: what `echo` and `printf` print, here
//! documents and here strings. Where text can only leave as text (a program's
//! arguments and environment, a path), the bytes are restored and then made
//! UTF-8 the way [`String::from_utf8_lossy`] does, as before stand-ins.
//!
//! Bytes read from outside the shell ([`decode`]) round-trip exactly: the
//! UTF-8 encoding of a stand-in is itself read as four bytes, four stand-ins.
//! A stand-in written as such in a script's text leaves the shell as a byte.

use std::borrow::Cow;

/// The first stand-in less 0x80: the stand-in for byte `b` is `BASE + b`.
const BASE: u32 = 0x10_FE00;

/// The lead bytes of a stand-in's UTF-8 encoding; the third byte is 0xBA or
/// 0xBB and the fourth carries the low six bits.
const LEAD: [u8; 2] = [0xF4, 0x8F];

/// The character that holds `byte` in shell text: the byte itself if ASCII,
/// otherwise its stand-in.
#[must_use]
pub fn char_for(byte: u8) -> char {
    if byte.is_ascii() {
        char::from(byte)
    } else {
        char::from_u32(BASE + u32::from(byte)).unwrap_or(char::REPLACEMENT_CHARACTER)
    }
}

/// The byte `c` stands in for, if it is a stand-in.
#[must_use]
pub fn byte_for(c: char) -> Option<u8> {
    u32::from(c).checked_sub(BASE).and_then(|b| u8::try_from(b).ok()).filter(|b| *b >= 0x80)
}

/// The byte a stand-in encoded at the start of `bytes` stands in for.
fn stand_in_at(bytes: &[u8]) -> Option<u8> {
    match *bytes {
        [0xF4, 0x8F, hi @ (0xBA | 0xBB), lo @ 0x80..=0xBF, ..] => {
            Some(0x80 | ((hi - 0xBA) << 6) | (lo - 0x80))
        }
        _ => None,
    }
}

/// Text read from outside the shell (a pipe, a file): valid UTF-8 stays as
/// is, and every other byte, including each byte of a stand-in's encoding,
/// becomes its stand-in, one per byte.
#[must_use]
pub fn decode(bytes: &[u8]) -> String {
    if !bytes.contains(&LEAD[0])
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        return text.to_owned();
    }
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            if byte_for(c).is_some() {
                let mut buf = [0; 4];
                out.extend(c.encode_utf8(&mut buf).bytes().map(char_for));
            } else {
                out.push(c);
            }
        }
        out.extend(chunk.invalid().iter().copied().map(char_for));
    }
    out
}

/// The bytes `text` holds: each stand-in becomes its byte.
#[must_use]
pub fn encode(text: &str) -> Cow<'_, [u8]> {
    restore(text.as_bytes())
}

/// `bytes` with each stand-in's UTF-8 encoding turned back into its byte: for
/// output built from shell text and raw bytes together, as `printf` builds.
#[must_use]
pub fn restore(bytes: &[u8]) -> Cow<'_, [u8]> {
    if !bytes.windows(2).any(|w| w == LEAD) {
        return Cow::Borrowed(bytes);
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if let Some(b) = stand_in_at(&bytes[i..]) {
            out.push(b);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Cow::Owned(out)
}

/// Shell text from bytes built out of shell text, as escape expansion builds
/// them: stand-ins first become their bytes, then the bytes are decoded.
#[must_use]
pub fn redecode(bytes: &[u8]) -> String {
    decode(&restore(bytes))
}

/// `text` as UTF-8 for where text must leave the shell as text: the bytes it
/// holds, made UTF-8 as [`String::from_utf8_lossy`] does.
#[must_use]
pub fn lossy(text: &str) -> Cow<'_, str> {
    match encode(text) {
        Cow::Borrowed(_) => Cow::Borrowed(text),
        Cow::Owned(bytes) => Cow::Owned(String::from_utf8_lossy(&bytes).into_owned()),
    }
}

/// [`lossy`] for an owned `text`, which it returns as is if it holds no
/// stand-in.
#[must_use]
pub fn into_lossy(text: String) -> String {
    if let Cow::Owned(bytes) = encode(&text) {
        return String::from_utf8_lossy(&bytes).into_owned();
    }
    text
}
