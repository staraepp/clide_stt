//! Audio ducking is unavailable on this platform.
#[derive(Debug)]
pub struct Ducked;
impl Ducked {
    pub fn engage() -> Option<Self> {
        None
    }
}
