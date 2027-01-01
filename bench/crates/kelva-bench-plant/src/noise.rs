//! Random numbers that a seed decides, and the noise of a reading.

/// What SplitMix64 adds to its state for each draw.
const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

/// 2^-53, which makes a part of 1 from 53 bits, without a rounding.
const PART_OF_53_BITS: f64 = 1.0 / (1_u64 << 53) as f64;

/// Draw number `nth` of SplitMix64 from `state`, counted from 1. Number 0 is the state itself, mixed.
///
/// A draw hangs on nothing but the two numbers, so any of them can be asked for without those before it. All
/// arithmetic wraps at 64 bits.
pub fn draw(state: u64, nth: u64) -> u64 {
    let mut bits = state.wrapping_add(nth.wrapping_mul(GAMMA));
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    bits ^ (bits >> 31)
}

/// The noise of signal number `signal` in the readings with number `step`, for noise of the size 1: the sum of twelve
/// even draws from 0 to 1, less 6. So its mean is 0, its standard deviation 1, and it is never past 6.
///
/// It is a function of its three numbers and keeps no state. So a signal that is added, or that nobody reads, moves no
/// other.
pub fn noise(seed: u64, signal: u64, step: u64) -> f64 {
    let of_the_signal = draw(draw(seed, 0) ^ signal, 0);
    let drawn_before = step.wrapping_mul(12);
    let mut sum = 0.0;
    for j in 1..=12 {
        let bits = draw(of_the_signal, drawn_before.wrapping_add(j)) >> 11;
        sum += bits as f64 * PART_OF_53_BITS;
    }
    sum - 6.0
}
