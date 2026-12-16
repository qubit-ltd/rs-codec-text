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
use qubit_codec::DecodeFailure;
use qubit_codec_text::Charset;
use qubit_codec_text::CharsetCodec;
use qubit_codec_text::CharsetDecodeError;
use qubit_codec_text::CharsetDecodeErrorKind;
use qubit_codec_text::CharsetEncodeResult;
use qubit_codec_text::Utf16;
use qubit_codec_text::Utf16ByteCodec;

type DecodedCharResult = Result<(char, NonZeroUsize), DecodeFailure<CharsetDecodeError>>;
type DecodeFn = unsafe fn(&mut Utf16ByteCodec, &[u8], usize) -> DecodedCharResult;
type EncodeFn = unsafe fn(&mut Utf16ByteCodec, &char, &mut [u8], usize) -> CharsetEncodeResult<usize>;

#[test]
fn test_utf16_byte_codec_exposes_encoder_and_decoder_contracts() {
    let codec = Utf16ByteCodec::new(ByteOrder::LittleEndian);

    assert_eq!(Charset::UTF_16LE, <Utf16ByteCodec as CharsetCodec>::charset(&codec));
    assert_eq!(2, <Utf16ByteCodec as Codec>::MIN_UNITS_PER_VALUE,);
    assert_eq!(
        Utf16::MAX_BYTES_PER_CHAR,
        <Utf16ByteCodec as Codec>::MAX_ENCODE_UNITS_PER_VALUE,
    );
    assert!(codec.can_encode_value(&'A'));
    assert_eq!(2, codec.encode_len(&'A'));

    assert_eq!(ByteOrder::LittleEndian, codec.byte_order());
    assert_eq!(Charset::UTF_16LE, codec.charset());
}

#[test]
fn test_utf16_byte_codec_encodes_and_decodes_bytes() {
    let mut codec = Utf16ByteCodec::new(ByteOrder::LittleEndian);
    let mut output = [0_u8; Utf16::MAX_BYTES_PER_CHAR];

    assert_eq!(4, unsafe {
        codec.encode(&'😀', &mut output, 0).expect("encode pair bytes")
    });
    let (decoded, consumed) = unsafe { codec.decode(&output, 0) }.expect("decode pair bytes");
    assert_eq!('😀', decoded);
    assert_eq!(4, consumed.get());
}

#[test]
fn test_utf16_byte_codec_decodes_bmp_and_reports_closed_tail_or_malformed_bytes() {
    let mut codec = Utf16ByteCodec::new(ByteOrder::BigEndian);

    let (decoded, consumed) = unsafe { codec.decode(&[0x00, 0x41], 0) }.expect("BMP bytes");
    assert_eq!('A', decoded);
    assert_eq!(2, consumed.get());

    let error = unsafe { codec.decode(&[0xd8, 0x3d], 0) }.expect_err("partial surrogate pair is incomplete");
    assert_eq!(4, super::incomplete_required(error));

    let error = unsafe { codec.decode(&[0xd8, 0x3d, 0x00, 0x41], 0) }
        .expect_err("high surrogate followed by BMP unit should fail");
    let error = super::invalid_source(error);
    assert_eq!(CharsetDecodeErrorKind::malformed(0x0041), error.kind());
    assert_eq!(2, error.index());

    let error = unsafe { codec.decode(&[0xde, 0x00], 0) }.expect_err("isolated low surrogate should fail");
    let error = super::invalid_source(error);
    assert_eq!(CharsetDecodeErrorKind::malformed(0xde00), error.kind());
    assert_eq!(0, error.index());
}

#[test]
fn test_utf16_byte_codec_encodes_bmp_and_supplementary_scalars() {
    let mut codec = Utf16ByteCodec::new(ByteOrder::LittleEndian);
    let mut output = [0_u8; Utf16::MAX_BYTES_PER_CHAR];

    assert_eq!(2, unsafe {
        codec.encode(&'A', &mut output, 0).expect("BMP byte encoding")
    });
    assert_eq!(4, unsafe {
        codec.encode(&'😀', &mut output, 0).expect("surrogate pair bytes")
    });

    assert!(codec.can_encode_value(&'😀'));
}

#[test]
fn test_utf16_byte_codec_direct_function_items_cover_trait_methods() {
    let mut codec = Utf16ByteCodec::new(ByteOrder::BigEndian);
    let new_fn: fn(ByteOrder) -> Utf16ByteCodec = Utf16ByteCodec::new;
    let byte_order: fn(Utf16ByteCodec) -> ByteOrder = Utf16ByteCodec::byte_order;
    let inherent_charset: fn(Utf16ByteCodec) -> Charset = std::hint::black_box(Utf16ByteCodec::charset);
    let trait_charset: fn(&Utf16ByteCodec) -> Charset = <Utf16ByteCodec as CharsetCodec>::charset;
    let min_units = <Utf16ByteCodec as Codec>::MIN_UNITS_PER_VALUE;
    let max_units = <Utf16ByteCodec as Codec>::MAX_ENCODE_UNITS_PER_VALUE;
    let encode_len: fn(&Utf16ByteCodec, &char) -> usize = <Utf16ByteCodec as Codec>::encode_len;
    let decode: DecodeFn = <Utf16ByteCodec as Codec>::decode;
    let encode: EncodeFn = std::hint::black_box(<Utf16ByteCodec as Codec>::encode);

    assert_eq!(ByteOrder::LittleEndian, byte_order(new_fn(ByteOrder::LittleEndian)));
    assert_eq!(Charset::UTF_16BE, inherent_charset(codec));
    assert_eq!(Charset::UTF_16BE, trait_charset(&codec));
    assert_eq!(2, min_units);
    assert_eq!(Utf16::MAX_BYTES_PER_CHAR, max_units);
    assert_eq!(4, encode_len(&codec, &'😀'));

    let mut output = [0_u8; Utf16::MAX_BYTES_PER_CHAR];
    assert_eq!(
        4,
        unsafe { encode(&mut codec, &'😀', &mut output, 0) }.expect("encode pair bytes")
    );
    let (decoded, consumed) = unsafe { decode(&mut codec, &output, 0) }.expect("decode pair bytes");
    assert_eq!(('😀', 4), (decoded, consumed.get()));
}

#[test]
fn test_utf16_byte_codec_reports_consumption_at_nonzero_input_index() {
    let cases = [
        (
            ByteOrder::LittleEndian,
            Charset::UTF_16LE,
            [0x58, 0x00, 0x00, 0xd8, 0x41, 0x00],
        ),
        (
            ByteOrder::BigEndian,
            Charset::UTF_16BE,
            [0x00, 0x58, 0xd8, 0x00, 0x00, 0x41],
        ),
    ];
    for (order, charset, input) in cases {
        let mut codec = Utf16ByteCodec::new(order);
        let start = 2;
        // SAFETY: Four bytes are readable at start; the minimum is two.
        let failure = unsafe { codec.decode(&input, start) }.expect_err("high surrogate before ASCII");
        let DecodeFailure::Invalid { source, consumed, .. } = failure else {
            panic!("expected malformed UTF-16 byte pair for {order:?}");
        };
        let width = consumed.expect("known malformed prefix width").get();
        assert_eq!(charset, source.charset(), "byte order {order:?}");
        assert_eq!(
            CharsetDecodeErrorKind::MalformedSequence { value: Some(0x41) },
            source.kind()
        );
        assert_eq!(4, source.index(), "byte order {order:?}");
        assert_eq!(2, width, "byte order {order:?}");
        assert_eq!(Some(width), source.consumed().map(|value| value.get()));
        // SAFETY: The recovery position has a complete two-byte ASCII unit.
        let (ch, used) = unsafe { codec.decode(&input, start + width) }.expect("following ASCII is preserved");
        assert_eq!(('A', 2), (ch, used.get()), "byte order {order:?}");
    }
}

#[test]
fn test_utf16_byte_codec_rejects_impossible_big_endian_surrogate_prefix() {
    let mut codec = Utf16ByteCodec::new(ByteOrder::BigEndian);
    let input = [0x58, 0x59, 0xd8, 0x00, 0x00];

    // The third byte rules out a low surrogate, so recovery starts at that
    // byte while consuming only the high-surrogate code unit.
    let failure = unsafe { codec.decode(&input, 2) }.expect_err("impossible high-surrogate prefix");
    let DecodeFailure::Invalid { source, consumed, .. } = failure else {
        panic!("expected malformed UTF-16 prefix");
    };
    assert_eq!(CharsetDecodeErrorKind::malformed(0x0000), source.kind());
    assert_eq!(4, source.index());
    assert_eq!(Some(2), source.consumed().map(NonZeroUsize::get));
    assert_eq!(Some(2), consumed.map(|width| width.get()));

    let mut codec = Utf16ByteCodec::new(ByteOrder::BigEndian);
    let failure =
        unsafe { codec.decode(&[0xd8, 0x00, 0xdc], 0) }.expect_err("possible low-surrogate prefix remains incomplete");
    assert_eq!(4, super::incomplete_required(failure));

    let mut codec = Utf16ByteCodec::new(ByteOrder::LittleEndian);
    let (decoded, consumed) =
        unsafe { codec.decode(&[0xd8, 0x00, 0x00], 0) }.expect("little-endian candidate is a complete BMP unit");
    assert_eq!((0x00d8 as char, 2), (decoded, consumed.get()));
}

#[test]
fn test_utf16_byte_codec_native_endian_impossible_surrogate_prefix() {
    let mut codec = Utf16ByteCodec::new(ByteOrder::NativeEndian);
    if cfg!(target_endian = "big") {
        let failure = unsafe { codec.decode(&[0xd8, 0x00, 0x00], 0) }
            .expect_err("native big-endian impossible prefix is malformed");
        let DecodeFailure::Invalid { source, consumed, .. } = failure else {
            panic!("expected malformed UTF-16 prefix");
        };
        assert_eq!(CharsetDecodeErrorKind::malformed(0), source.kind());
        assert_eq!(2, source.index());
        assert_eq!(Some(2), source.consumed().map(NonZeroUsize::get));
        assert_eq!(Some(2), consumed.map(|width| width.get()));
    } else {
        let (decoded, consumed) = unsafe { codec.decode(&[0xd8, 0x00, 0x00], 0) }
            .expect("native little-endian candidate is a complete BMP unit");
        assert_eq!((0x00d8 as char, 2), (decoded, consumed.get()));
    }
}
