//! Sines and the like that come out the same everywhere, to the last bit. Each
//! system's own rounds in its own way, and a battle that goes on from there soon
//! goes another way: a recording made on Linux wouldn't play on Windows. `glam` is
//! told to use the same ones.
pub trait Same: Sized {
    fn sinf(self) -> Self;
    fn cosf(self) -> Self;
    fn atanf(self) -> Self;
    fn atan2f(self, x: Self) -> Self;
    fn asinf(self) -> Self;
    fn acosf(self) -> Self;
    fn hypotf(self, o: Self) -> Self;
    fn power(self, n: Self) -> Self;
    fn lnf(self) -> Self;
}
impl Same for f32 {
    fn sinf(self) -> f32 { libm::sinf(self) }
    fn cosf(self) -> f32 { libm::cosf(self) }
    fn atanf(self) -> f32 { libm::atanf(self) }
    fn atan2f(self, x: f32) -> f32 { libm::atan2f(self, x) }
    fn asinf(self) -> f32 { libm::asinf(self) }
    fn acosf(self) -> f32 { libm::acosf(self) }
    fn hypotf(self, o: f32) -> f32 { libm::hypotf(self, o) }
    fn power(self, n: f32) -> f32 { libm::powf(self, n) }
    fn lnf(self) -> f32 { libm::logf(self) }
}

#[cfg(test)]
mod tests {
    use super::Same;
    #[test]
    fn battles_use_no_others() {
        for (file, text) in [("sim", include_str!("sim.rs")), ("ai", include_str!("ai.rs")), ("terrain", include_str!("terrain.rs")), ("kit", include_str!("kit.rs")), ("shape", include_str!("shape.rs")), ("input", include_str!("input.rs"))] {
            for f in [".sin(", ".cos(", ".tan(", ".sin_cos(", ".atan(", ".atan2(", ".asin(", ".acos(", ".hypot(", ".powf(", ".ln(", ".exp(", ".log2(", ".mul_add("] { assert!(!text.contains(f), "{file} has {f}"); }
        }
    }
    #[test]
    fn they_are_what_they_were() {
        // Worked out once, so that a new version of the library can't change them unseen.
        let mut h = 0u32;
        for n in -2000..2000 {
            let x = n as f32 * 0.0137;
            for v in [x.sinf(), x.cosf(), x.atanf(), x.atan2f(0.7), (x / 28.0).asinf(), (x / 28.0).acosf(), x.hypotf(1.3), x.abs().power(0.083), (x.abs() + 1.0).lnf(), glam::Mat4::from_rotation_y(x).x_axis.x] { h = h.rotate_left(5) ^ v.to_bits(); }
        }
        assert_eq!(h, 2764515915);
    }
}
