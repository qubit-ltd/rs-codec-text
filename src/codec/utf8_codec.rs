// =============================================================================
//    Copyright (c) 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
use core::num::NonZeroUsize;

use qubit_codec::Codec;
use qubit_utils::SliceRange;
use qubit_utils::UncheckedSlice;
use qubit_utils::nonzero;

use crate::Charset;
use crate::CharsetCodec;
use crate::CharsetDecodeError;
use crate::CharsetDecodeErrorKind;
use crate::CharsetDecodeResult;
use crate::CharsetEncodeError;
use crate::CharsetEncodeResult;
use crate::Unicode;
use crate::Utf8;
use crate::error::CharsetCodecDecodeResult;

/// UTF-8 byte-buffer charset codec.
///
/// # Examples
///
/// ```rust
/// use qubit_codec::Codec;
/// use qubit_codec_text::{
///     CharsetCodec,
///     Charset,
///     Utf8,
///     Utf8Codec,
/// };
///
/// let mut codec = Utf8Codec;
/// assert_eq!(Charset::UTF_8, codec.charset());
/// assert_eq!(
///     Utf8::MAX_UNITS_PER_CHAR,
///     <Utf8Codec as Codec>::MAX_ENCODE_UNITS_PER_VALUE,
/// );
///
/// let mut output = [0_u8; Utf8::MAX_BYTES_PER_CHAR];
/// let written = codec.encode_len(&'é');
/// unsafe {
///     codec.encode(&'é', &mut output, 0).expect("buffer fits");
/// }
/// let (value, consumed) = unsafe {
///     codec.decode(&output[..written], 0).expect("valid UTF-8")
/// };
/// assert_eq!(('é', written), (value, consumed.get()));
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Utf8Codec;

impl Utf8Codec {
    /// Returns the UTF-8 encoding descriptor.
    ///
    /// # Returns
    ///
    /// Returns [`Charset::UTF_8`].
    #[must_use]
    #[inline]
    pub const fn charset(self) -> Charset {
        Charset::UTF_8
    }
}

impl CharsetCodec for Utf8Codec {
    /// Returns UTF-8 charset descriptor.
    ///
    /// # Returns
    ///
    /// Returns [`Charset::UTF_8`].
    #[inline]
    fn charset(&self) -> Charset {
        Charset::UTF_8
    }
}

impl Codec for Utf8Codec {
    /// Unicode scalar value produced by decoding or accepted for encoding.
    type Value = char;
    /// UTF-8 byte stored in the input and output buffers.
    type Unit = u8;
    /// Charset-specific failure produced when a byte sequence is invalid or
    /// incomplete.
    type DecodeError = CharsetDecodeError;
    /// Charset-specific failure used when a character cannot be encoded.
    type EncodeError = CharsetEncodeError;

    const MIN_UNITS_PER_VALUE: usize = 1;
    const MAX_ENCODE_UNITS_PER_VALUE: usize = Utf8::MAX_UNITS_PER_CHAR;

    const MAX_DECODE_UNITS_PER_VALUE: usize = Utf8::MAX_UNITS_PER_CHAR;

    /// Returns the number of UTF-8 bytes required to encode `ch`.
    ///
    /// # Parameters
    ///
    /// * `ch` - Unicode scalar value whose UTF-8 width is measured.
    ///
    /// # Returns
    ///
    /// The number of bytes in the character's UTF-8 encoding.
    #[inline]
    fn encode_len(&self, ch: &char) -> usize {
        Utf8::byte_len(*ch)
    }

    /// Decodes one UTF-8 character from the input buffer.
    ///
    /// # Parameters
    ///
    /// * `input` - Input bytes containing the character or an incomplete
    ///   prefix.
    /// * `input_index` - Start offset of the character in `input`.
    ///
    /// # Returns
    ///
    /// The decoded character and its non-zero byte width.
    ///
    /// # Errors
    ///
    /// Returns a codec failure for malformed or incomplete UTF-8.
    ///
    /// # Safety
    ///
    /// At least [`Codec::MIN_UNITS_PER_VALUE`] bytes must be readable from
    /// `input_index`.
    #[inline]
    unsafe fn decode(&mut self, input: &[u8], input_index: usize) -> CharsetCodecDecodeResult<(char, NonZeroUsize)> {
        // SAFETY: Codec::decode requires at least MIN_UNITS_PER_VALUE (one
        // byte).
        let (ch, consumed) =
            unsafe { decode_prefix(input, input_index) }.map_err(CharsetDecodeError::into_codec_failure)?;
        debug_assert!(consumed.get() <= input.len().saturating_sub(input_index));
        Ok((ch, consumed))
    }

    /// Encodes one character into the output buffer.
    ///
    /// # Parameters
    ///
    /// * `ch` - Character to encode.
    /// * `output` - Destination byte buffer.
    /// * `output_index` - Start offset of the reserved output range.
    ///
    /// # Returns
    ///
    /// The number of bytes written.
    ///
    /// # Errors
    ///
    /// This UTF-8 codec can encode every Rust `char`, so it returns no encoding
    /// error for a valid reserved range.
    ///
    /// # Safety
    ///
    /// `output` must have `self.encode_len(ch)` writable bytes from
    /// `output_index`.
    #[inline]
    unsafe fn encode(&mut self, ch: &char, output: &mut [u8], output_index: usize) -> CharsetEncodeResult<usize> {
        // SAFETY: Codec::encode guarantees encode_len(ch) writable bytes.
        let written = unsafe { encode_char(*ch, output, output_index) };
        debug_assert_eq!(written, Utf8::byte_len(*ch));
        debug_assert!(written <= output.len().saturating_sub(output_index));
        Ok(written)
    }
}

/// Decodes the first UTF-8 character from a closed byte slice starting at
/// `index`.
///
/// The caller provides at least one readable byte from `index`, matching
/// [`Codec::MIN_UNITS_PER_VALUE`].
/// The helper checks the width indicated by a multibyte leading byte before
/// reading continuation bytes. A truncated sequence returns
/// [`CharsetDecodeErrorKind::IncompleteSequence`]; single-byte characters are
/// decoded directly.
///
/// # Parameters
///
/// * `input` - UTF-8 byte slice to decode from.
/// * `index` - Start offset in `input`; at least one byte must be readable.
///
/// # Returns
///
/// Returns the decoded character and the non-zero number of consumed bytes.
///
/// # Errors
///
/// * `CharsetDecodeErrorKind::MalformedSequence` when the first byte or
///   continuation bytes are invalid for UTF-8.
/// * `CharsetDecodeErrorKind::IncompleteSequence` when EOF appears before the
///   complete UTF-8 sequence is available.
///
/// # Safety
///
/// `index` must be strictly smaller than `input.len()`.
#[inline]
unsafe fn decode_prefix(input: &[u8], index: usize) -> CharsetDecodeResult<(char, NonZeroUsize)> {
    debug_assert!(index < input.len());
    // SAFETY: The caller guarantees that at least one byte is readable from
    // `index`.
    let first = unsafe { UncheckedSlice::read(input, index) };
    let length = match Utf8::byte_len_from_leading_byte(first) {
        Some(length) => length,
        None => {
            let kind = CharsetDecodeErrorKind::malformed(first as u32);
            return Err(CharsetDecodeError::new(Charset::UTF_8, kind, index));
        }
    };
    if !SliceRange::range_fits(input.len(), index, length) {
        // SAFETY: The helper's one-byte minimum range was established above.
        unsafe { validate_partial(input, index)? };
        let kind = CharsetDecodeErrorKind::IncompleteSequence {
            required: length,
            available: input.len() - index,
        };
        return Err(CharsetDecodeError::new(Charset::UTF_8, kind, index));
    }
    let code_point = match length {
        1 => first as u32,
        2 => {
            // SAFETY: range_fits above established the complete two-byte
            // sequence.
            unsafe { decode_two(input, index)? }
        }
        3 => {
            // SAFETY: range_fits above established the complete three-byte
            // sequence.
            unsafe { decode_three(input, index)? }
        }
        4 => {
            // SAFETY: range_fits above established the complete four-byte
            // sequence.
            unsafe { decode_four(input, index)? }
        }
        _ => unreachable!("UTF-8 sequence length is limited to four bytes"),
    };
    let ch = Unicode::to_char(code_point).expect("well-formed UTF-8 decodes to a Unicode scalar");
    Ok((ch, nonzero(length)))
}

/// Encodes one Unicode scalar value into UTF-8 at `index` in `output`.
///
/// The function writes the byte sequence for `ch` and returns how many bytes
/// were written.
///
/// # Parameters
///
/// * `ch` - The character to encode.
/// * `output` - Destination buffer.
/// * `index` - Start offset in `output`; `Utf8::byte_len(ch)` bytes must be
///   writable from this offset.
///
/// # Returns
///
/// The number of UTF-8 bytes written (`1..=4`).
///
/// # Safety
///
/// `output` must have `Utf8::byte_len(ch)` writable bytes starting at `index`.
#[inline]
unsafe fn encode_char(ch: char, output: &mut [u8], index: usize) -> usize {
    let length = Utf8::byte_len(ch);
    // SAFETY: The helper precondition guarantees `length` writable bytes from
    // `index`, and `subslice_mut` constructs exactly that range.
    let target = unsafe { UncheckedSlice::subslice_mut(output, index, length) };
    ch.encode_utf8(target);
    length
}

/// Decodes a two-byte UTF-8 sequence starting at `index`.
///
/// # Parameters
///
/// * `input` - Byte slice containing the sequence.
/// * `index` - Start offset of a two-byte leading byte.
///
/// # Returns
///
/// The decoded Unicode scalar value as a `u32` on success.
///
/// # Errors
///
/// * `CharsetDecodeErrorKind::MalformedSequence` when the second byte is not a
///   valid UTF-8 continuation byte.
///
/// # Safety
///
/// `input` must contain the complete two-byte sequence starting at `index`,
/// with a valid two-byte UTF-8 leading byte at `index`.
#[inline]
unsafe fn decode_two(input: &[u8], index: usize) -> CharsetDecodeResult<u32> {
    // SAFETY: The required complete two-byte sequence includes its first byte.
    let first = unsafe { byte_at(input, index) };
    // SAFETY: The required complete two-byte sequence includes both bytes.
    let second = unsafe { validate_second_byte(input, index)? };
    Ok((((first & 0x1f) as u32) << 6) | ((second & 0x3f) as u32))
}

/// Validates the bytes already present in an incomplete UTF-8 prefix.
///
/// This is used after the total sequence length is known, to catch malformed
/// continuation bytes before more data arrives.
///
/// # Parameters
///
/// * `input` - Prefix slice being decoded.
/// * `index` - Start offset of the current UTF-8 sequence.
///
/// # Returns
///
/// `Ok(())` if currently available bytes are structurally valid, otherwise a
/// decoding error describing the first malformed position.
///
/// # Safety
///
/// `index` must be strictly smaller than `input.len()`.
#[inline]
unsafe fn validate_partial(input: &[u8], index: usize) -> CharsetDecodeResult<()> {
    if SliceRange::range_fits(input.len(), index, 2) {
        // SAFETY: range_fits established two readable bytes.
        unsafe { validate_second_byte(input, index)? };
    }
    if SliceRange::range_fits(input.len(), index, 3) {
        // SAFETY: range_fits established three readable bytes.
        unsafe { validate_continuation_byte(input, index, 2)? };
    }
    Ok(())
}

/// Checks whether `second` is legal for a UTF-8 leading byte `first`.
///
/// # Parameters
///
/// * `first` - UTF-8 leading byte.
/// * `second` - Byte to validate as the first continuation-like byte.
///
/// # Returns
///
/// `true` when the pair `(first, second)` is valid for UTF-8 sequence decoding,
/// otherwise `false`.
#[inline]
fn is_valid_second_byte(first: u8, second: u8) -> bool {
    match first {
        0xc2..=0xdf | 0xe1..=0xec | 0xee..=0xef | 0xf1..=0xf3 => Utf8::is_continuation_byte(second),
        0xe0 => (0xa0..=0xbf).contains(&second),
        0xed => (0x80..=0x9f).contains(&second),
        0xf0 => (0x90..=0xbf).contains(&second),
        0xf4 => (0x80..=0x8f).contains(&second),
        _ => false,
    }
}

/// Decodes a three-byte UTF-8 sequence starting at `index`.
///
/// # Parameters
///
/// * `input` - Byte slice containing the sequence.
/// * `index` - Start offset of a three-byte leading byte.
///
/// # Returns
///
/// The decoded Unicode scalar value as a `u32` on success.
///
/// # Errors
///
/// * `CharsetDecodeErrorKind::MalformedSequence` when the second or third byte
///   is invalid.
///
/// # Safety
///
/// `input` must contain the complete three-byte sequence starting at `index`,
/// with a valid three-byte UTF-8 leading byte at `index`.
#[inline]
unsafe fn decode_three(input: &[u8], index: usize) -> CharsetDecodeResult<u32> {
    // SAFETY: The complete sequence range includes its first byte.
    let first = unsafe { byte_at(input, index) };
    // SAFETY: The complete sequence range includes its first two bytes.
    let second = unsafe { validate_second_byte(input, index)? };
    // SAFETY: The complete sequence range includes byte offset 2.
    let third = unsafe { validate_continuation_byte(input, index, 2)? };
    Ok((((first & 0x0f) as u32) << 12) | (((second & 0x3f) as u32) << 6) | ((third & 0x3f) as u32))
}

/// Decodes a four-byte UTF-8 sequence starting at `index`.
///
/// # Parameters
///
/// * `input` - Byte slice containing the sequence.
/// * `index` - Start offset of a four-byte leading byte.
///
/// # Returns
///
/// The decoded Unicode scalar value as a `u32` on success.
///
/// # Errors
///
/// * `CharsetDecodeErrorKind::MalformedSequence` when any continuation byte is
///   invalid.
///
/// # Safety
///
/// `input` must contain the complete four-byte sequence starting at `index`,
/// with a valid four-byte UTF-8 leading byte at `index`.
#[inline]
unsafe fn decode_four(input: &[u8], index: usize) -> CharsetDecodeResult<u32> {
    // SAFETY: The complete sequence range includes its first byte.
    let first = unsafe { byte_at(input, index) };
    // SAFETY: The complete sequence range includes its first two bytes.
    let second = unsafe { validate_second_byte(input, index)? };
    // SAFETY: The complete sequence range includes byte offset 2.
    let third = unsafe { validate_continuation_byte(input, index, 2)? };
    // SAFETY: The complete sequence range includes byte offset 3.
    let fourth = unsafe { validate_continuation_byte(input, index, 3)? };
    Ok((((first & 0x07) as u32) << 18)
        | (((second & 0x3f) as u32) << 12)
        | (((third & 0x3f) as u32) << 6)
        | ((fourth & 0x3f) as u32))
}

/// Validates the first continuation-like byte after a UTF-8 leading byte.
///
/// # Parameters
///
/// * `input` - Byte slice containing the sequence.
/// * `index` - Offset of the leading byte.
///
/// # Returns
///
/// The validated second byte, or a malformed-sequence error.
///
/// # Errors
///
/// Returns an error when the second byte is not valid for the leading byte.
///
/// # Safety
///
/// `input` must contain at least two readable bytes starting at `index`.
#[inline]
unsafe fn validate_second_byte(input: &[u8], index: usize) -> CharsetDecodeResult<u8> {
    // SAFETY: The required two-byte range includes the leading byte.
    let first = unsafe { byte_at(input, index) };
    // SAFETY: The required two-byte range includes index + 1 without overflow.
    let second = unsafe { byte_at(input, index + 1) };
    if is_valid_second_byte(first, second) {
        Ok(second)
    } else {
        Err(malformed_byte_error(second, index.saturating_add(1), nonzero(1)))
    }
}

/// Validates a regular UTF-8 continuation byte at `offset` from `index`.
///
/// # Parameters
///
/// * `input` - Byte slice containing the sequence.
/// * `index` - Offset of the leading byte.
/// * `offset` - Distance from `index` to the continuation byte.
///
/// # Returns
///
/// The validated continuation byte.
///
/// # Errors
///
/// Returns a malformed-sequence error when the byte is not a continuation byte.
///
/// # Safety
///
/// `input` must contain a readable byte at `index + offset`, and that addition
/// must not overflow.
#[inline]
unsafe fn validate_continuation_byte(input: &[u8], index: usize, offset: usize) -> CharsetDecodeResult<u8> {
    // SAFETY: The caller establishes the requested byte range and
    // non-overflowing offset.
    let byte = unsafe { byte_at(input, index + offset) };
    if Utf8::is_continuation_byte(byte) {
        Ok(byte)
    } else {
        Err(malformed_byte_error(
            byte,
            index.saturating_add(offset),
            NonZeroUsize::new(offset).expect("UTF-8 consumed width is non-zero"),
        ))
    }
}

/// Creates a malformed-byte error with consumed width metadata.
///
/// # Parameters
///
/// * `byte` - Invalid byte represented in the error kind.
/// * `index` - Position of that byte in the input.
/// * `consumed` - Non-zero width attributed to the malformed prefix.
///
/// # Returns
///
/// A UTF-8 decode error carrying the supplied byte position and width.
fn malformed_byte_error(byte: u8, index: usize, consumed: NonZeroUsize) -> CharsetDecodeError {
    let kind = CharsetDecodeErrorKind::malformed(byte as u32);
    CharsetDecodeError::new(Charset::UTF_8, kind, index).with_consumed(consumed)
}

/// Reads one byte from an already checked slice.
///
/// # Parameters
///
/// * `input` - Slice from which the byte is read.
/// * `index` - Byte position within `input`.
///
/// # Returns
///
/// The byte stored at `index`.
///
/// # Safety
///
/// `index` must be strictly smaller than `input.len()`.
#[inline]
unsafe fn byte_at(input: &[u8], index: usize) -> u8 {
    debug_assert!(index < input.len());
    // SAFETY: The caller establishes `index < input.len()` as required above.
    unsafe { UncheckedSlice::read(input, index) }
}
