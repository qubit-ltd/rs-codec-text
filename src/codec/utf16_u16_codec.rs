// =============================================================================
//    Copyright (c) 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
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

/// Combined UTF-16 `u16` code-unit codec.
///
/// `Utf16U16Codec` works with UTF-16 code units rather than serialized bytes.
/// Use [`crate::Utf16ByteCodec`] when the input or output is a byte stream with
/// an explicit byte order.
///
/// # Invariant
///
/// `u16` units are interpreted as host `u16` values that already contain
/// UTF-16 code units. This codec does not define a serialized byte order. Data
/// stored in files, sent over a network, or exchanged across byte streams must
/// be serialized with [`crate::Utf16ByteCodec`] first.
///
/// # Examples
///
/// ```rust
/// use qubit_codec::Codec;
/// use qubit_codec_text::{
///     CharsetCodec,
///     Charset,
///     Utf16,
///     Utf16U16Codec,
/// };
///
/// let mut codec = Utf16U16Codec;
/// assert_eq!(Charset::UTF_16, codec.charset());
/// assert_eq!(
///     Utf16::MAX_UNITS_PER_CHAR,
///     <Utf16U16Codec as Codec>::MAX_ENCODE_UNITS_PER_VALUE,
/// );
///
/// let mut output = [0_u16; Utf16::MAX_UNITS_PER_CHAR];
/// let written = codec.encode_len(&'😀');
/// unsafe {
///     codec.encode(&'😀', &mut output, 0).expect("buffer fits");
/// }
/// let (value, consumed) = unsafe {
///     codec.decode(&output[..written], 0).expect("valid UTF-16")
/// };
/// assert_eq!(('😀', written), (value, consumed.get()));
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Utf16U16Codec;

impl Utf16U16Codec {
    /// Returns the UTF-16 encoding descriptor.
    ///
    /// # Returns
    ///
    /// Returns [`Charset::UTF_16`].
    #[must_use]
    #[inline]
    pub const fn charset(self) -> Charset {
        Charset::UTF_16
    }
}

impl CharsetCodec for Utf16U16Codec {
    /// Returns UTF-16 charset descriptor.
    ///
    /// # Returns
    ///
    /// Returns [`Charset::UTF_16`].
    #[inline]
    fn charset(&self) -> Charset {
        Charset::UTF_16
    }
}

impl Codec for Utf16U16Codec {
    /// Unicode scalar value produced by decoding or consumed by encoding.
    type Value = char;

    /// Host `u16` values containing UTF-16 code units, not serialized bytes.
    type Unit = u16;

    /// Charset error used when a UTF-16 unit sequence cannot be decoded.
    type DecodeError = CharsetDecodeError;

    /// Charset error used when a Unicode scalar cannot be encoded.
    type EncodeError = CharsetEncodeError;

    const MIN_UNITS_PER_VALUE: usize = 1;
    const MAX_ENCODE_UNITS_PER_VALUE: usize = Utf16::MAX_UNITS_PER_CHAR;

    const MAX_DECODE_UNITS_PER_VALUE: usize = Utf16::MAX_UNITS_PER_CHAR;

    /// Returns the number of UTF-16 units required to encode `ch`.
    ///
    /// # Parameters
    ///
    /// * `ch` - Unicode scalar value whose encoded width is measured.
    ///
    /// # Returns
    ///
    /// The number of UTF-16 code units needed to represent `ch`.
    #[inline]
    fn encode_len(&self, ch: &char) -> usize {
        Utf16::unit_len(*ch)
    }

    /// Decodes one Unicode scalar beginning at `input_index`.
    ///
    /// # Parameters
    ///
    /// * `input` - UTF-16 code-unit buffer containing the value.
    /// * `input_index` - Boundary at which decoding starts.
    ///
    /// # Returns
    ///
    /// The decoded scalar and its non-zero width in UTF-16 code units.
    /// # Errors
    ///
    /// Returns a codec failure when the input is malformed or ends within a
    /// surrogate pair.
    ///
    /// # Safety
    ///
    /// The caller must provide at least one readable unit from `input_index`.
    #[inline]
    unsafe fn decode(
        &mut self,
        input: &[u16],
        input_index: usize,
    ) -> CharsetCodecDecodeResult<(char, core::num::NonZeroUsize)> {
        // SAFETY: Codec::decode requires at least one readable unit.
        let (ch, consumed) =
            unsafe { decode_units_prefix(input, input_index) }.map_err(CharsetDecodeError::into_codec_failure)?;
        debug_assert!(consumed.get() <= input.len().saturating_sub(input_index));
        Ok((ch, consumed))
    }

    /// Encodes `ch` into the reserved UTF-16 code-unit range.
    ///
    /// # Parameters
    ///
    /// * `ch` - Unicode scalar value to encode.
    /// * `output` - Destination buffer for UTF-16 code units.
    /// * `output_index` - Start of the writable range reserved by the caller.
    ///
    /// # Returns
    ///
    /// The number of UTF-16 code units written.
    ///
    /// # Errors
    ///
    /// This implementation does not return an encoding error for a Rust `char`.
    ///
    /// # Safety
    ///
    /// The caller must provide at least `encode_len(ch)` writable units from
    /// `output_index`.
    #[inline]
    unsafe fn encode(&mut self, ch: &char, output: &mut [u16], output_index: usize) -> CharsetEncodeResult<usize> {
        // SAFETY: Codec::encode guarantees encode_len(ch) writable units.
        let written = unsafe { encode_units_char(*ch, output, output_index) };
        debug_assert_eq!(written, ch.len_utf16());
        debug_assert!(written <= output.len().saturating_sub(output_index));
        Ok(written)
    }
}

/// Decodes the first UTF-16 character from a closed `u16` buffer.
///
/// The function handles three cases:
/// 1. ASCII/non-surrogate units decode to a single `char`.
/// 2. High-surrogate pairs are combined with the following unit into one scalar
///    value.
/// 3. Isolated low-surrogates are rejected as malformed.
///
/// # Parameters
///
/// * `input` - UTF-16 unit slice to decode from. At least one unit must be
///   readable from `index`; the helper checks that a second unit is available
///   before reading a surrogate pair.
/// * `index` - Start offset in `input`; at least one unit must be readable.
///
/// # Returns
///
/// Returns the decoded character and the non-zero number of consumed UTF-16
/// units.
///
/// # Errors
///
/// * `CharsetDecodeErrorKind::MalformedSequence` for invalid UTF-16 code-unit
///   structure, such as invalid high/low surrogate pairing. Surrogates are
///   valid UTF-16 code units only inside well-formed pairs, so malformed pair
///   structure is reported as a sequence error rather than as an independently
///   decoded scalar value.
/// * `CharsetDecodeErrorKind::IncompleteSequence` when EOF appears before a
///   complete surrogate pair is available.
///
/// # Panics
///
/// This function does not panic for invalid UTF-16 input because invalid input
/// is surfaced as `CharsetDecodeError`.
///
/// # Safety
///
/// `input` must have at least one readable unit starting at `index`.
#[inline]
unsafe fn decode_units_prefix(input: &[u16], index: usize) -> CharsetDecodeResult<(char, core::num::NonZeroUsize)> {
    debug_assert!(index < input.len());
    // SAFETY: The caller guarantees that at least one unit is readable from
    // `index`.
    let first = unsafe { UncheckedSlice::read(input, index) };
    if Utf16::is_high_surrogate(first) {
        if !SliceRange::range_fits(input.len(), index, 2) {
            let kind = CharsetDecodeErrorKind::IncompleteSequence {
                required: 2,
                available: input.len() - index,
            };
            return Err(CharsetDecodeError::new(Charset::UTF_16, kind, index));
        }
        // SAFETY: range_fits above established both units and the safe offset.
        let second = unsafe { unit_at(input, index + 1) };
        match Utf16::compose_pair(first, second).and_then(Unicode::to_char) {
            Some(ch) => Ok((ch, nonzero(2))),
            None => {
                let kind = CharsetDecodeErrorKind::malformed(second as u32);
                Err(CharsetDecodeError::new(Charset::UTF_16, kind, index.saturating_add(1))
                    .with_consumed(core::num::NonZeroUsize::MIN))
            }
        }
    } else if Utf16::is_low_surrogate(first) {
        let kind = CharsetDecodeErrorKind::malformed(first as u32);
        Err(CharsetDecodeError::new(Charset::UTF_16, kind, index))
    } else {
        let ch = char::from_u32(first as u32).expect("non-surrogate UTF-16 unit is a scalar value");
        Ok((ch, core::num::NonZeroUsize::MIN))
    }
}

/// Reads one UTF-16 unit from an already checked slice.
///
/// # Parameters
///
/// * `input` - Slice whose previously checked unit is read.
/// * `index` - Index of the readable unit.
///
/// # Safety
///
/// `index` must be strictly smaller than `input.len()`.
#[inline]
unsafe fn unit_at(input: &[u16], index: usize) -> u16 {
    debug_assert!(index < input.len());
    // SAFETY: The helper precondition establishes `index < input.len()`.
    unsafe { UncheckedSlice::read(input, index) }
}

/// Encodes one character into UTF-16 `u16` units at `index` in `output`.
///
/// The helper returns how many UTF-16 units are written:
/// one for BMP scalars, two for supplementary scalars.
///
/// # Parameters
///
/// * `ch` - The character to encode.
/// * `output` - Destination unit buffer.
/// * `index` - Start offset in `output`; `Utf16::unit_len(ch)` units must be
///   writable from this offset.
///
/// # Returns
///
/// The number of written UTF-16 units (`1` or `2`).
///
/// # Safety
///
/// `output` must have `Utf16::unit_len(ch)` writable units starting at `index`.
#[inline]
unsafe fn encode_units_char(ch: char, output: &mut [u16], index: usize) -> usize {
    let length = Utf16::unit_len(ch);
    debug_assert!(
        SliceRange::range_fits(output.len(), index, length),
        "index + length exceeds output length"
    );
    let code_point = ch as u32;
    if length == 1 {
        // SAFETY: The required one-unit range includes index.
        unsafe { UncheckedSlice::write(output, index, code_point as u16) };
    } else {
        // SAFETY: The required two-unit range includes index.
        unsafe {
            UncheckedSlice::write(
                output,
                index,
                Utf16::high_surrogate(code_point).expect("supplementary scalar has high surrogate"),
            );
        }
        // SAFETY: The required two-unit range includes index + 1 without
        // overflow.
        unsafe {
            UncheckedSlice::write(
                output,
                index + 1,
                Utf16::low_surrogate(code_point).expect("supplementary scalar has low surrogate"),
            );
        }
    }
    length
}
