//! Writing synthesised speech to WAV files.

use std::path::Path;

use super::Audio;

/// Writes `audio` as 16-bit mono PCM. Used for `vert --wav` and in tests.
pub fn write(path: &Path, audio: &Audio) -> Result<(), hound::Error> {
    let mut writer = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 1,
            sample_rate: audio.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for sample in &audio.samples {
        writer.write_sample((sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
    }
    writer.finalize()
}
