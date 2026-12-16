//! Just enough linear algebra for a 3D camera. Matrices are column-major
//! (`m[column][row]`), matching WGSL, and use wgpu's 0..1 clip-space depth.

pub type Vec3 = [f32; 3];
pub type Mat4 = [[f32; 4]; 4];

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn normalize(a: Vec3) -> Vec3 {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

/// Right-handed perspective projection with depth mapped to 0..1.
pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    let mut m = [[0.0; 4]; 4];
    m[0][0] = f / aspect;
    m[1][1] = f;
    m[2][2] = far / (near - far);
    m[2][3] = -1.0;
    m[3][2] = near * far / (near - far);
    m
}

/// Right-handed orthographic projection of the view-space box `l..r`, `b..t`,
/// `-near..-far`, with depth mapped to 0..1. No perspective: parallel rays, as
/// from the sun.
pub fn orthographic(l: f32, r: f32, b: f32, t: f32, near: f32, far: f32) -> Mat4 {
    let mut m = [[0.0; 4]; 4];
    m[0][0] = 2.0 / (r - l);
    m[1][1] = 2.0 / (t - b);
    m[2][2] = 1.0 / (near - far);
    m[3][0] = -(r + l) / (r - l);
    m[3][1] = -(t + b) / (t - b);
    m[3][2] = near / (near - far);
    m[3][3] = 1.0;
    m
}

/// Right-handed view matrix looking from `eye` at `target`.
pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let f = normalize(sub(target, eye));
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0],
    ]
}

/// `a * b` (apply `b` first, then `a`).
pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut r = [[0.0; 4]; 4];
    for (c, col) in r.iter_mut().enumerate() {
        for (row, out) in col.iter_mut().enumerate() {
            *out = (0..4).map(|k| a[k][row] * b[c][k]).sum();
        }
    }
    r
}

/// Transforms a point and performs the perspective divide.
/// Like `project`, but `None` for points behind the camera.
pub fn project_visible(m: &Mat4, p: Vec3) -> Option<Vec3> {
    let w: f32 = (0..3).map(|c| m[c][3] * p[c]).sum::<f32>() + m[3][3];
    (w > 1e-4).then(|| project(m, p))
}

pub fn project(m: &Mat4, p: Vec3) -> Vec3 {
    let v = [p[0], p[1], p[2], 1.0];
    let o: Vec<f32> = (0..4)
        .map(|r| (0..4).map(|c| m[c][r] * v[c]).sum())
        .collect();
    [o[0] / o[3], o[1] / o[3], o[2] / o[3]]
}

/// The six clip planes of a view-projection matrix (left, right, bottom, top, near, far),
/// each as `[a, b, c, d]` with `a*x + b*y + c*z + d >= 0` meaning inside. Assumes 0..1 depth.
pub fn frustum_planes(m: &Mat4) -> [[f32; 4]; 6] {
    let row = |r: usize| [m[0][r], m[1][r], m[2][r], m[3][r]];
    let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let sub4 = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    [
        add(r3, r0),
        sub4(r3, r0),
        add(r3, r1),
        sub4(r3, r1),
        r2,
        sub4(r3, r2),
    ]
}

/// Whether an axis-aligned box could be visible (false only if fully outside a plane).
pub fn aabb_in_frustum(planes: &[[f32; 4]; 6], min: Vec3, max: Vec3) -> bool {
    planes.iter().all(|p| {
        // The box corner furthest along the plane normal.
        let x = if p[0] >= 0.0 { max[0] } else { min[0] };
        let y = if p[1] >= 0.0 { max[1] } else { min[1] };
        let z = if p[2] >= 0.0 { max[2] } else { min[2] };
        p[0] * x + p[1] * y + p[2] * z + p[3] >= 0.0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_vp() -> Mat4 {
        let view = look_at([0.0, 0.0, 10.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        mul(&perspective(1.0, 1.0, 0.1, 100.0), &view)
    }

    #[test]
    fn box_in_front_is_visible() {
        let planes = frustum_planes(&test_vp());
        assert!(aabb_in_frustum(
            &planes,
            [-1.0, -1.0, -1.0],
            [1.0, 1.0, 1.0]
        ));
    }

    #[test]
    fn box_behind_far_and_beside_are_culled() {
        let planes = frustum_planes(&test_vp());
        assert!(
            !aabb_in_frustum(&planes, [-1.0, -1.0, 20.0], [1.0, 1.0, 22.0]),
            "behind the eye"
        );
        assert!(
            !aabb_in_frustum(&planes, [-1.0, -1.0, -200.0], [1.0, 1.0, -150.0]),
            "past far plane"
        );
        assert!(
            !aabb_in_frustum(&planes, [100.0, -1.0, -1.0], [102.0, 1.0, 1.0]),
            "far to the side"
        );
    }
}
