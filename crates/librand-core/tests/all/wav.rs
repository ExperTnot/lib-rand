//! Also used by the tests of the other crates.

/// A song of silence: 8 bits, 1000 samples a second.
pub fn wav(seconds: u32) -> Vec<u8> {
    let samples = seconds * 1000;
    let mut data = b"RIFF".to_vec();
    data.extend((36 + samples).to_le_bytes());
    data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    data.extend(1000_u32.to_le_bytes());
    data.extend(1000_u32.to_le_bytes());
    data.extend(b"\x01\0\x08\0data");
    data.extend(samples.to_le_bytes());
    data.extend((0..samples).map(|_| 128));
    data
}
