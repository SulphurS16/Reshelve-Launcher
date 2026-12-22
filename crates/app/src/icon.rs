/// Reshelve's icon: game cases on a shelf that make an R. The one that leans is the game going back.
/// Drawn at any size, for the window and (by build.rs) for the program file.
///
/// The colour of the case that goes back.
pub const CASE: [u8; 3] = [110, 181, 255];

const CASES: [f32; 3] = [240.0, 243.0, 248.0];
const SHELF: [f32; 3] = [98.0, 111.0, 133.0];
const GROUND: [[f32; 3]; 2] = [[36.0, 43.0, 57.0], [16.0, 20.0, 29.0]];

/// How far a point is from a box with round corners, less than nothing inside it.
fn from_box(x: f32, y: f32, [x0, y0, x1, y1]: [f32; 4], round: f32) -> f32 {
    let (u, v) = ((x - (x0 + x1) / 2.0).abs() - (x1 - x0) / 2.0 + round, (y - (y0 + y1) / 2.0).abs() - (y1 - y0) / 2.0 + round);
    u.max(0.0).hypot(v.max(0.0)) + u.max(v).min(0.0) - round
}

/// The same for a shape with straight edges.
fn from_shape(x: f32, y: f32, corners: [[f32; 2]; 4]) -> f32 {
    let (mut far, mut inside) = (f32::MAX, false);
    for i in 0..4 {
        let ([ax, ay], [bx, by]) = (corners[i], corners[(i + 3) % 4]);
        let (ex, ey, wx, wy) = (bx - ax, by - ay, x - ax, y - ay);
        let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
        far = far.min((wx - ex * t).hypot(wy - ey * t));
        if (ay > y) != (by > y) && x < ax + ex * wy / ey {
            inside = !inside;
        }
    }
    if inside { -far } else { far }
}

/// The picture, a square of so many points, as red, green, blue and how solid it is.
pub fn draw(size: u32, case: [u8; 3]) -> Vec<u8> {
    let n = size as f32;
    // Small ones have their straight edges on whole points, so they stay sharp.
    let on = |v: f32| if size <= 64 { (v * n).round() / n } else { v };
    let gap = on(0.036).max(1.0 / n);
    let (up, base) = (on(0.165), on(0.765));
    let stem = [on(0.225), up, on(0.37), base];
    let bowl = [stem[2] + gap, up, on(0.765), on(0.475)];
    let shelf = base + if size > 20 { gap } else { 0.0 };
    let board = shelf..=shelf + on(0.05).max(1.0 / n);
    // It leans to the left, with its foot on the shelf. Drawn a little smaller and then made round.
    const LEAN: f32 = 0.7265;
    const ROUND: f32 = 0.016;
    let (top, foot, side) = (bowl[3] + gap + ROUND, base - ROUND, ROUND * 1.236);
    let left = |y: f32| 0.632 - LEAN * (base - y) + side;
    let wide = 0.179 - 2.0 * side;
    let leg = [[left(top), top], [left(top) + wide, top], [left(foot) + wide, foot], [left(foot), foot]];
    // What is cut out of the case above it says that it is to be played.
    let (px, py, play) = ((bowl[0] + bowl[2]) / 2.0 + 0.004, (up + bowl[3]) / 2.0, if size > 24 { 0.092 } else { 0.105 });

    let parts = if size <= 64 { 8 } else { 4 };
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for column in 0..size {
            let (mut sum, mut seen) = ([0.0; 3], 0.0);
            for part in 0..parts * parts {
                let x = (column as f32 + ((part % parts) as f32 + 0.5) / parts as f32) / n;
                let y = (row as f32 + ((part / parts) as f32 + 0.5) / parts as f32) / n;
                if from_box(x, y, [0.0, 0.0, 1.0, 1.0], 0.225) > 0.0 {
                    continue;
                }
                let ground: [f32; 3] = std::array::from_fn(|i| GROUND[0][i] + (GROUND[1][i] - GROUND[0][i]) * y);
                let bend = if x > (bowl[0] + bowl[2]) / 2.0 { 0.11 } else { 0.026 };
                let (u, v) = ((x - px) / play, (y - py) / play);
                let colour = if from_box(x, y, stem, 0.026) < 0.0 {
                    CASES
                } else if from_box(x, y, bowl, bend) < 0.0 {
                    if u > -0.62 && v.abs() < 1.0 - (u + 0.62) / 1.62 { ground } else { CASES }
                } else if from_shape(x, y, leg) < ROUND {
                    case.map(f32::from)
                } else if board.contains(&y) {
                    SHELF
                } else {
                    ground
                };
                for (s, c) in sum.iter_mut().zip(colour) {
                    *s += c;
                }
                seen += 1.0;
            }
            rgba.extend(sum.map(|s| (s / f32::max(seen, 1.0)).round() as u8));
            rgba.push((seen / (parts * parts) as f32 * 255.0).round() as u8);
        }
    }
    rgba
}
