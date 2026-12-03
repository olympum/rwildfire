// SPDX-License-Identifier: GPL-3.0-or-later
// JWildfire 9.20 FlameRendererView camera matrix; see NOTICE.md.
pub(crate) fn matrix(pitch: f64, yaw: f64, roll: f64, bank: f64) -> [[f64; 3]; 3] {
    let angles = [pitch, -yaw, roll, bank].map(|v| v * std::f64::consts::PI / 180.0);
    let [sp, sy, sr, sb] = angles.map(crate::fast_sin::sin);
    let [cp, cy, cr, cb] = angles.map(crate::fast_sin::cos);
    let a = sp * sb * sr - cb * cr;
    let b = cr * sp * sb + cb * sr;
    [
        [
            -cp * sr * sy - a * cy,
            -cp * cy * sr + a * sy,
            cb * sp * sr + cr * sb,
        ],
        [
            cp * cr * sy + b * cy,
            cp * cr * cy - b * sy,
            -cb * cr * sp + sb * sr,
        ],
        [-cp * cy * sb + sp * sy, cp * sb * sy + cy * sp, cp * cb],
    ]
}
