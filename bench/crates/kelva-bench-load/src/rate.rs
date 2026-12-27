//! Whether the points changed about as often as the mix says.

#[cfg(test)]
mod tests;

/// Whether `made` changes are what `configured` gives on average: within 5 % of it, or within three standard deviations.
///
/// The changes come at random, each of them alone, so their number has a Poisson distribution, and its standard deviation
/// is the root of the mean. Three of them are more than 5 % below a mean of 3,600 changes, which is where a class with
/// few changes needs them, and less above it. Of the runs that are as they should be, one in 370 is further off than
/// that when the mean is some dozens and below 3,600, and practically none far above it.
pub fn holds(configured: f64, made: u64) -> bool {
    let off = (made as f64 - configured).abs();
    off <= configured / 20.0 || off <= 3.0 * configured.sqrt()
}
