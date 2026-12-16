//! TPDF dither from floating-point audio to 16-bit.

/// Quantises `f32` samples (full scale ±1.0) to 16-bit with triangular
/// (TPDF) dither of ±1 LSB, so the rounding error becomes plain noise rather
/// than distortion that follows the music.
///
/// The noise comes from a fixed-seed generator, so converting the same file
/// twice writes the same bytes.
pub(crate) struct Dither {
    state: u64,
}

impl Dither {
    pub(crate) fn new() -> Self {
        Self {
            state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    pub(crate) fn quantise(&mut self, sample: f32) -> i16 {
        let noise = self.uniform() - self.uniform();
        (sample * 32_768.0 + noise)
            .round()
            .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
    }

    /// A uniform value in [0, 1) (xorshift64*).
    fn uniform(&mut self) -> f32 {
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        let bits = self.state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        bits as f32 / (1u64 << 24) as f32
    }
}
