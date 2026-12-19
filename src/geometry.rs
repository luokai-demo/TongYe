//! Continuous corners for the island and GDI+ installer. See shaders/corners.hlsl
//! for the implicit D3D11 form. Keep the same diagonal inset as a circular arc.
pub const REACH: f32 = 1.419739;

pub fn inset_radius(outer: f32, inset: f32) -> f32 {
    (outer - inset).max(0.)
}

// Weights relative to the two tangent points, measured from the corner.
// The normalized ray intersects x³ + y³ = 1, with zero curvature on both axes.
pub fn fillet(t: f32) -> (f32, f32) {
    let u = 1. - t;
    let d = (t * t * t + u * u * u).cbrt();
    (1. - t / d, 1. - u / d)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smooth_edge_is_monotone_symmetric_and_flat_at_contact() {
        let mut last = (1., 0.);
        for i in 0..=128 {
            let t = i as f32 / 128.;
            let (x, y) = fillet(t);
            assert!(x <= last.0 && y >= last.1 && x >= 0. && y <= 1.);
            assert_eq!(fillet(1. - t), (y, x));
            last = (x, y);
        }
        assert_eq!(last, (0., 1.));
        assert!(fillet(0.01).1 < 0.000001);
        assert!((fillet(0.5).0 * REACH - (1. - 0.5_f32.sqrt())).abs() < 0.0001);
        assert_eq!(inset_radius(16., 8.), 8.);
        assert_eq!(inset_radius(10., 18.), 0.);
    }
}
