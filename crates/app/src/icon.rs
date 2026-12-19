/// The launcher's icon until it has its own: a light on a dark ground. Drawn at any size, for the
/// window and (by build.rs) for the program file.
pub fn draw(size: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let n = size as f32;
    for y in 0..size {
        for x in 0..size {
            let (u, v) = ((x as f32 + 0.5) / n * 2.0 - 1.0, (y as f32 + 0.5) / n * 2.0 - 1.0);
            // A square with round corners.
            let (qx, qy) = ((u.abs() - 0.62).max(0.0), (v.abs() - 0.62).max(0.0));
            let shape = ((0.36 - (qx * qx + qy * qy).sqrt()) * n * 0.5).clamp(0.0, 1.0);
            // A triangle pointing right.
            let inside = (u + 0.30).min((0.52 - u - v.abs() * 1.35) * 0.6);
            let light = (inside * n * 0.5).clamp(0.0, 1.0);
            let at = |a: f32, b: f32| (a + (b - a) * light) as u8;
            rgba.extend([at(22.0, 240.0), at(25.0, 160.0), at(32.0, 75.0), (shape * 255.0) as u8]);
        }
    }
    rgba
}
