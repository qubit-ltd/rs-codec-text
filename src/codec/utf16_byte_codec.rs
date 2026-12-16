// =============================================================================
//    Copyright (c) 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
use core::num::NonZeroUsize;

use qubit_codec::ByteOrder;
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
use crate::Utf16;
use crate::error::CharsetCodecDecodeResult;

/// Combined byte-serialized UTF-16 codec.
///
/// The codec uses one configured byte order for both decoding and encoding. It
/// does not detect, consume, or emit a BOM automatically; callers should use
/// [`crate::UnicodeBom`] when a byte stream may carry an explicit BOM.
///
/// # Examples
///
/// ```rust
/// use qubit_codec::{
///     ByteOrder,
///     Codec,
/// };
/// use qubit_codec_text::{
///     CharsetCodec,
///     Charset,
///     Utf16,
///     Utf16ByteCodec,
/// };
///
/// let mut codec = Utf16ByteCodec::new(ByteOrder::LittleEndian);
/// assert_eq!(Charset::UTF_16LE, codec.charset());
/// assert_eq!(
///     Utf16::MAX_BYTES_PER_CHAR,
///     <Utf16ByteCodec as Codec>::MAX_ENCODE_UNITS_PER_VALUE,
/// );
///
/// let mut output = [0_u8; Utf16::MAX_BYTES_PER_CHAR];
/// let written = codec.encode_len(&'😀');
/// unsafe {
///     codec.encode(&'😀', &mut output, 0).expect("buffer fits");
/// }
/// let (value, consumed) = unsafe {
///     codec.decode(&output[..written], 0).expect("valid UTF-16LE")
/// };
/// assert_eq!(('😀', written), (value, consumed.get()));
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Utf16ByteCodec {
    /// Byte order used by both encoder and decoder paths.
    byte_order: ByteOrder,
}

impl Utf16ByteCodec {
    /// Creates a byte-serialized UTF-16 codec.
    ///
    /// # Parameters
    ///
    /// - `byte_order`: The byte order used by the byte buffer.
    ///
    /// # Returns
    ///
    /// Returns a UTF-16 byte codec.
    #[inline]
    #[must_use]
    pub const fn new(byte_order: ByteOrder) -> Self {
        Self { byte_order }
    }

    /// Returns the configured byte order.
    ///
    /// # Returns
    ///
    /// Returns the byte order used by this codec.
    #[inline]
    #[must_use]
    pub const fn byte_order(self) -> ByteOrder {
        self.byte_order
    }

    /// Returns the fixed-endian UTF-16 charset descriptor.
    ///
    /// # Returns
    ///
    /// Returns [`Charset::UTF_16LE`] or [`Charset::UTF_16BE`] according to this
    /// codec's configured byte order.
    #[inline]
    #[must_use]
    pub const fn charset(self) -> Charset {
        Charset::from_utf16_byte_order(self.byte_order)
    }
}

impl CharsetCodec for Utf16ByteCodec {
    /// Returns the fixed-endian UTF-16 charset for the configured byte order.
    ///
    /// # Returns
    ///
    /// Returns [`Charset::UTF_16BE`] for [`ByteOrder::BigEndian`] and
    /// [`Charset::UTF_16LE`] for [`ByteOrder::LittleEndian`].
    /// [`ByteOrder::NativeEndian`] selects the corresponding charset for the
    /// target platform's native byte order.
    #[inline]
    fn charset(&self) -> Charset {
        Charset::from_utf16_byte_order(self.byte_order)
    }
}

impl Codec for Utf16ByteCodec {
    /// Unicode scalar value produced or consumed by this codec.
    type Value = char;
    /// Serialized UTF-16 bytes, stored in the configured byte order.
    type Unit = u8;
    /// Failure reported when the input does not contain valid UTF-16.
    type DecodeError = CharsetDecodeError;
    /// Failure reported when a character cannot be encoded by this codec.
    type EncodeError = CharsetEncodeError;

    const MIN_UNITS_PER_VALUE: usize = 2;
    const MAX_ENCODE_UNITS_PER_VALUE: usize = Utf16::MAX_BYTES_PER_CHAR;

    const MAX_DECODE_UNITS_PER_VALUE: usize = Utf16::MAX_BYTES_PER_CHAR;

    /// Returns the byte count required to encode `ch` as UTF-16.
    ///
    /// # Parameters
    ///
    /// - `ch`: Character whose UTF-16 representation is measured.
    ///
    /// # Returns
    ///
    /// The number of bytes required to encode the character.
    #[inline]
    fn encode_len(&self, ch: &char) -> usize {
        Utf16::unit_len(*ch) * 2
    }

    /// Decodes one character from the configured byte order.
    ///
    /// # Parameters
    ///
    /// - `input`: UTF-16 byte buffer.
    /// - `input_index`: Offset of the first byte to decode.
    ///
    /// # Returns
    ///
    /// The decoded character and the non-zero number of bytes consumed.
    ///
    /// # Errors
    ///
    /// Returns a codec failure when the bytes are incomplete or malformed
    /// UTF-16. Explicit big endian and native big endian on a big-endian target
    /// may reject a three-byte prefix early when its third byte rules out a
    /// low surrogate. With a start index of `0`, both `D8 00 41` and
    /// `D8 00 41 42` are diagnosed at index `2` after consuming `2` bytes; the
    /// raw diagnostic values are `0x41` and `0x4142`, respectively. In either
    /// case, the first unread byte after consumption is still `41`.
    ///
    /// # Safety
    ///
    /// `input` must contain at least [`Self::MIN_UNITS_PER_VALUE`] readable
    /// bytes starting at `input_index`.
    #[inline]
    unsafe fn decode(&mut self, input: &[u8], input_index: usize) -> CharsetCodecDecodeResult<(char, NonZeroUsize)> {
        // SAFETY: Codec::decode requires the two-byte minimum readable unit.
        let (ch, consumed) = unsafe { decode_bytes_prefix(input, input_index, self.byte_order) }
            .map_err(CharsetDecodeError::into_codec_failure)?;
        debug_assert!(consumed.get() <= input.len().saturating_sub(input_index));
        Ok((ch, consumed))
    }

    /// Encodes `ch` into the configured byte order and returns bytes written.
    ///
    /// # Parameters
    ///
    /// - `ch`: Character to encode.
    /// - `output`: Destination byte buffer.
    /// - `output_index`: Offset of the first output byte.
    ///
    /// # Returns
    ///
    /// The number of bytes written.
    ///
    /// # Errors
    ///
    /// Returns an encoding failure if the character cannot be encoded.
    ///
    /// # Safety
    ///
    /// `output` must have `self.encode_len(ch)` writable bytes starting at
    /// `output_index`.
    #[inline]
    unsafe fn encode(&mut self, ch: &char, output: &mut [u8], output_index: usize) -> CharsetEncodeResult<usize> {
        // SAFETY: Codec::encode guarantees encode_len(ch) writable bytes.
        let written = unsafe { encode_bytes_char(*ch, output, self.byte_order, output_index) };
        debug_assert_eq!(written, ch.len_utf16() * 2);
        debug_assert!(written <= output.len().saturating_sub(output_index));
        Ok(written)
    }
}

/// Decodes the first UTF-16 character from a closed byte buffer.
///
/// The input bytes are interpreted with `byte_order`, then decoded using UTF-16
/// surrogate rules.
///
/// # Parameters
///
/// * `input` - UTF-16 encoded byte slice. At least two bytes must be readable
///   from `index`; the helper checks that four bytes are available before
///   reading the second unit of a surrogate pair.
/// * `index` - Start byte offset in `input`; at least two bytes must be
///   readable.
/// * `byte_order` - Byte order used to read UTF-16 units.
///
/// # Returns
///
/// Returns the decoded character and the non-zero number of consumed bytes.
///
/// # Errors
///
/// * `CharsetDecodeErrorKind::MalformedSequence` for invalid UTF-16 byte
///   sequences or malformed surrogate usage. Surrogates are valid UTF-16 code
///   units only inside well-formed pairs, so malformed pair structure is
///   reported as a sequence error rather than as an independently decoded
///   scalar value.
/// * `CharsetDecodeErrorKind::IncompleteSequence` when EOF appears before a
///   complete UTF-16 unit or surrogate pair is available.
///
/// # Safety
///
/// `input` must contain at least two readable bytes starting at `index`.
#[inline]
unsafe fn decode_bytes_prefix(
    input: &[u8],
    index: usize,
    byte_order: ByteOrder,
) -> CharsetDecodeResult<(char, NonZeroUsize)> {
    let charset = Charset::from_utf16_byte_order(byte_order);
    debug_assert!(SliceRange::range_fits(input.len(), index, 2));
    let available = input.len() - index;
    // SAFETY: The two-byte minimum range was established by Codec::decode.
    let first = unsafe { read_ordered_u16(input, index, byte_order) };
    if Utf16::is_high_surrogate(first) {
        if available < 4 {
            let is_big_endian = byte_order == ByteOrder::BigEndian
                || (byte_order == ByteOrder::NativeEndian && cfg!(target_endian = "big"));
            if is_big_endian && available == 3 && !(0xdc..=0xdf).contains(&input[index + 2]) {
                let kind = CharsetDecodeErrorKind::malformed(input[index + 2] as u32);
                return Err(CharsetDecodeError::new(charset, kind, index.saturating_add(2)).with_consumed(nonzero(2)));
            }
            let kind = CharsetDecodeErrorKind::IncompleteSequence { required: 4, available };
            return Err(CharsetDecodeError::new(charset, kind, index));
        }
        // SAFETY: available >= 4 establishes the full pair and non-overflowing
        // offset.
        let second = unsafe { read_ordered_u16(input, index + 2, byte_order) };
        match Utf16::compose_pair(first, second).and_then(Unicode::to_char) {
            Some(ch) => Ok((ch, nonzero(4))),
            None => {
                let kind = CharsetDecodeErrorKind::malformed(second as u32);
                Err(CharsetDecodeError::new(charset, kind, index.saturating_add(2)).with_consumed(nonzero(2)))
            }
        }
    } else if Utf16::is_low_surrogate(first) {
        let kind = CharsetDecodeErrorKind::malformed(first as u32);
        Err(CharsetDecodeError::new(charset, kind, index).with_consumed(nonzero(2)))
    } else {
        let ch = char::from_u32(first as u32).expect("non-surrogate UTF-16 unit is a scalar value");
        Ok((ch, nonzero(2)))
    }
}

/// Encodes one character into byte-serialized UTF-16 at `index` in `output`.
///
/// # Parameters
///
/// * `ch` - The character to encode.
/// * `output` - Byte destination.
/// * `byte_order` - Byte order for writing UTF-16 units.
/// * `index` - Start byte offset in `output`; `Utf16::unit_len(ch) * 2` bytes
///   must be writable from this offset.
///
/// # Returns
///
/// The number of bytes written (`2` for BMP, `4` for supplementary).
///
/// # Safety
///
/// `output` must have `Utf16::unit_len(ch) * 2` writable bytes starting at
/// `index`.
#[inline]
unsafe fn encode_bytes_char(ch: char, output: &mut [u8], byte_order: ByteOrder, index: usize) -> usize {
    let required = Utf16::unit_len(ch) * 2;
    debug_assert!(SliceRange::range_fits(output.len(), index, required));
    let code_point = ch as u32;
    if required == 2 {
        // SAFETY: The required output range contains the first UTF-16 unit.
        unsafe { write_ordered_u16(output, index, code_point as u16, byte_order) };
    } else {
        let high = Utf16::high_surrogate(code_point).expect("supplementary scalar has high surrogate");
        let low = Utf16::low_surrogate(code_point).expect("supplementary scalar has low surrogate");
        // SAFETY: The four-byte output range contains the first unit.
        unsafe { write_ordered_u16(output, index, high, byte_order) };
        // SAFETY: The four-byte output range contains the second unit and
        // prevents offset overflow.
        unsafe { write_ordered_u16(output, index + 2, low, byte_order) };
    }
    required
}

/// Reads one endian-aware `u16` value from an already checked byte slice.
///
/// # Parameters
///
/// - `input`: Source byte slice.
/// - `index`: Start byte offset. The caller must guarantee two bytes are
///   available from this offset.
/// - `byte_order`: Byte order used to interpret the two bytes.
///
/// # Returns
///
/// Returns the decoded UTF-16 unit.
///
/// # Safety
///
/// `input` must have two readable bytes starting at `index`.
#[inline]
unsafe fn read_ordered_u16(input: &[u8], index: usize, byte_order: ByteOrder) -> u16 {
    // SAFETY: The required two-byte range includes its first byte.
    let first = unsafe { UncheckedSlice::read(input, index) };
    // SAFETY: The required two-byte range includes index + 1 without overflow.
    let second = unsafe { UncheckedSlice::read(input, index + 1) };
    let bytes = [first, second];
    match byte_order {
        ByteOrder::BigEndian => u16::from_be_bytes(bytes),
        ByteOrder::LittleEndian => u16::from_le_bytes(bytes),
        ByteOrder::NativeEndian => u16::from_ne_bytes(bytes),
    }
}

/// Writes one endian-aware `u16` value into an already checked byte slice.
///
/// # Parameters
///
/// - `output`: Destination byte slice.
/// - `index`: Start byte offset. The caller must guarantee two bytes are
///   writable from this offset.
/// - `unit`: UTF-16 unit to write.
/// - `byte_order`: Byte order used to serialize the unit.
///
/// # Safety
///
/// `output` must have two writable bytes starting at `index`.
#[inline]
unsafe fn write_ordered_u16(output: &mut [u8], index: usize, unit: u16, byte_order: ByteOrder) {
    let bytes = match byte_order {
        ByteOrder::BigEndian => unit.to_be_bytes(),
        ByteOrder::LittleEndian => unit.to_le_bytes(),
        ByteOrder::NativeEndian => unit.to_ne_bytes(),
    };
    // SAFETY: The required two-byte range includes its first byte.
    unsafe { UncheckedSlice::write(output, index, bytes[0]) };
    // SAFETY: The required two-byte range includes index + 1 without overflow.
    unsafe { UncheckedSlice::write(output, index + 1, bytes[1]) };
}
