//! Guest sprites shared by SMT IV and Apocalypse. Run after each title has
//! observed the original positions for its native menus and input layout.
use zakuro_gpu::{
    registers::{REG_TEXTURE0_DIMENSIONS, REG_TEXTURE0_FORMAT, REG_TEXTURE_CONFIG},
    shader::{ShaderUnit, Vec4},
};

/// Scale about a point in the guest's rotated clip space. Invert the
/// complete sprite basis so a rotating effect stays on its static icon.
pub fn scale_about(
    m: &[Vec4],
    vertices: &mut [[Vec4; 16]],
    anchor: [f32; 2],
    scale: [f32; 2],
) -> bool {
    let [a, b, _, tx] = m[1];
    let [c, d, _, ty] = m[0];
    let det = a * d - b * c;
    if !det.is_finite() || det.abs() < 1e-12 {
        return false;
    }
    for v in vertices {
        let [u, w, _, _] = v[0];
        let dx = (a * u + b * w + tx - anchor[0]) * (scale[0] - 1.);
        let dy = (c * u + d * w + ty - anchor[1]) * (scale[1] - 1.);
        v[0][0] += (d * dx - b * dy) / det;
        v[0][1] += (a * dy - c * dx) / det;
    }
    true
}

pub fn fit(inverse: f32, regs: &[u32], vs: &ShaderUnit, quad: &mut [[Vec4; 16]]) {
    if quad.len() != 4 || regs[REG_TEXTURE_CONFIG] & 1 == 0 {
        return;
    }
    let [x, y, z, _] = quad[0][0];
    let [right, bottom, ..] = quad[3][0];
    let [sx, 0., 0., tx] = vs.float_uniforms[1] else {
        return;
    };
    // The 3DS top screen is rotated. The second row maps guest X, with
    // a different translation for each digit in a floating damage label.
    if vs.float_uniforms[3] != [0., 0., 0., 1.] || sx >= 0. {
        return;
    }
    let sheet = regs[REG_TEXTURE0_DIMENSIONS];
    let format = regs[REG_TEXTURE0_FORMAT] & 15;
    let portrait = match (sheet, format, z * 256.) {
        (0x0100_0100, 0, 191.) => 256.,
        (0x0200_0200, 13, 105.) => 512.,
        _ => 0.,
    };
    let damage = z == 15. / 256.
        && matches!(sheet, 0x0080_0040 | 0x0080_0080)
        && format == 5
        && (vs.float_uniforms[0][1] * 120. - sx * 200.).abs() < 0.0001;
    if !damage
        && !(portrait > 0.
            && sx == -0.005
            && tx == 1.
            && (right - x).abs() == portrait
            && bottom - y == portrait
            && (quad[3][2][0] - quad[0][2][0]).abs() == 1.
            && (quad[3][2][1] - quad[0][2][1]).abs() == 1.)
    {
        return;
    }
    // All pieces use the same screen-space origin, even when the guest
    // expresses their positions in separate local coordinate systems.
    let pivot = -tx / sx;
    for v in quad {
        v[0][0] = pivot + (v[0][0] - pivot) * inverse;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top() -> ShaderUnit {
        let mut vs = ShaderUnit::new();
        vs.float_uniforms[0] = [0., -1. / 120., 0., 1.];
        vs.float_uniforms[1] = [-0.005, 0., 0., 1.];
        vs.float_uniforms[3] = [0., 0., 0., 1.];
        vs
    }

    #[test]
    fn rotating_sprites_stay_anchored_in_screen_space() {
        let mut vs = top();
        vs.float_uniforms[1] = [0., -0.005, 0., -0.8];
        vs.float_uniforms[0] = [1. / 120., 0., 0., 0.9];
        let mut v = [[[0.; 4]; 16]; 2];
        v[1][0] = [12., 40., 0., 1.];
        let anchor = v[1];
        assert!(scale_about(
            &vs.float_uniforms[..],
            &mut v,
            [-1., 1.],
            [0.5, 0.75]
        ));
        assert_eq!(v[1], anchor);
        assert!((v[0][0][0] - 3.).abs() < 0.00001);
        assert!((v[0][0][1] - 20.).abs() < 0.00001);
        vs.float_uniforms[1] = [0.; 4];
        let copy = v;
        assert!(!scale_about(
            &vs.float_uniforms[..],
            &mut v,
            [-1., 1.],
            [0.5, 0.75]
        ));
        assert_eq!(v, copy);
    }

    #[test]
    fn both_portraits_keep_their_aspect_without_moving_other_layers() {
        let mut vs = top();
        let mut r = [0; 256];
        r[REG_TEXTURE_CONFIG] = 1;
        for (size, format, depth, x) in [(256, 0, 191., 160.), (512, 13, 105., 49.)] {
            r[REG_TEXTURE0_DIMENSIONS] = (size << 16) | size;
            r[REG_TEXTURE0_FORMAT] = format;
            let w = size as f32;
            let mut quad = [[[0.; 4]; 16]; 4];
            quad[0][0] = [x, -43., depth / 256., 1.];
            quad[3][0] = [x + w, w - 43., depth / 256., 1.];
            quad[3][2] = [1., 1., 0., 1.];
            for aspect in [1.6, 16. / 9., 21. / 9.] {
                let mut fitted = quad;
                fit((5. / 3.) / aspect, &r, &vs, &mut fitted);
                let width = fitted[3][0][0] - fitted[0][0][0];
                assert!((width * aspect / (5. / 3.) - w).abs() < 0.001);
                assert_eq!(fitted[3][2], quad[3][2]);
                assert_eq!(fitted[0][0][1..], quad[0][0][1..]);
            }
            vs.float_uniforms[1][0] = -0.00625;
            let mut copy = quad;
            fit(0.75, &r, &vs, &mut copy);
            assert_eq!(copy, quad);
            vs = top();
            quad[3][2][0] = 0.5;
            let mut copy = quad;
            fit(0.75, &r, &vs, &mut copy);
            assert_eq!(copy, quad);
        }
    }

    #[test]
    fn damage_digits_and_weak_label_keep_their_relative_origins() {
        let mut vs = top();
        let mut r = [0; 256];
        r[REG_TEXTURE_CONFIG] = 1;
        r[REG_TEXTURE0_FORMAT] = 5;
        for (sheet, cx, x) in [
            (0x0080_0040, 185., -6.),
            (0x0080_0040, 197., -6.),
            (0x0080_0080, 183., -23.),
        ] {
            let mut v = [[[0.; 4]; 16]; 4];
            v[0][0] = [x, 0., 15. / 256., 1.];
            vs.float_uniforms[1][3] = 1. - cx / 200.;
            r[REG_TEXTURE0_DIMENSIONS] = sheet;
            fit(0.75, &r, &vs, &mut v);
            assert!((cx + v[0][0][0] - (200. + (cx + x - 200.) * 0.75)).abs() < 0.001);
        }
    }
}
