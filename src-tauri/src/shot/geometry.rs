//! Normalized rect (0..1) → integer pixel crop inside an image.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Map normalized selection to inclusive-start exclusive-end style pixel rect.
/// Rejects non-finite, non-positive size, empty image, or origin/span that cannot
/// form a non-empty crop inside the image (e.g. `nx == 1.0` → origin at `img_w`).
/// Does not expand past the image edge; returns `Err("选区太小")` instead of panicking
/// when a 1px force-clamp would require `min > max`.
pub fn norm_to_pixel(
    nx: f64,
    ny: f64,
    nw: f64,
    nh: f64,
    img_w: u32,
    img_h: u32,
) -> Result<PixelRect, String> {
    if img_w == 0 || img_h == 0 {
        return Err("图像尺寸无效".into());
    }
    if ![nx, ny, nw, nh].iter().all(|v| v.is_finite()) {
        return Err("选区参数无效".into());
    }
    if nw <= 0.0 || nh <= 0.0 {
        return Err("选区太小".into());
    }

    let iw = img_w as f64;
    let ih = img_h as f64;
    let x0 = (nx.clamp(0.0, 1.0) * iw).floor() as i64;
    let y0 = (ny.clamp(0.0, 1.0) * ih).floor() as i64;
    let x1 = ((nx + nw).clamp(0.0, 1.0) * iw).ceil() as i64;
    let y1 = ((ny + nh).clamp(0.0, 1.0) * ih).ceil() as i64;

    let x0 = x0.clamp(0, img_w as i64);
    let y0 = y0.clamp(0, img_h as i64);

    // Origin at/past the far edge: force-1px clamp would need min > max and panic.
    if x0 >= img_w as i64 || y0 >= img_h as i64 {
        return Err("选区太小".into());
    }

    let x1 = x1.clamp(x0 + 1, img_w as i64);
    let y1 = y1.clamp(y0 + 1, img_h as i64);

    Ok(PixelRect {
        x: x0 as u32,
        y: y0 as u32,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_frame() {
        let r = norm_to_pixel(0.0, 0.0, 1.0, 1.0, 1920, 1080).unwrap();
        assert_eq!(
            r,
            PixelRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080
            }
        );
    }

    #[test]
    fn quarter_top_left() {
        let r = norm_to_pixel(0.0, 0.0, 0.5, 0.5, 100, 100).unwrap();
        assert_eq!(
            r,
            PixelRect {
                x: 0,
                y: 0,
                width: 50,
                height: 50
            }
        );
    }

    #[test]
    fn clamps_to_image() {
        let r = norm_to_pixel(0.9, 0.9, 0.5, 0.5, 100, 100).unwrap();
        assert_eq!(r.x + r.width, 100);
        assert_eq!(r.y + r.height, 100);
        assert!(r.width >= 1 && r.height >= 1);
    }

    #[test]
    fn rejects_zero_image() {
        assert!(norm_to_pixel(0.0, 0.0, 1.0, 1.0, 0, 100).is_err());
    }

    #[test]
    fn rejects_non_positive_norm_size() {
        assert!(norm_to_pixel(0.1, 0.1, 0.0, 0.2, 100, 100).is_err());
        assert!(norm_to_pixel(0.1, 0.1, 0.2, -0.1, 100, 100).is_err());
    }

    #[test]
    fn rejects_nan() {
        assert!(norm_to_pixel(f64::NAN, 0.0, 0.2, 0.2, 100, 100).is_err());
    }

    #[test]
    fn rejects_origin_at_far_edge_nx() {
        // nx == 1.0 → x0 == img_w; force-1px clamp would panic without guard
        let err = norm_to_pixel(1.0, 0.0, 0.1, 0.2, 100, 100).unwrap_err();
        assert_eq!(err, "选区太小");
    }

    #[test]
    fn rejects_origin_at_far_edge_ny() {
        let err = norm_to_pixel(0.0, 1.0, 0.2, 0.1, 100, 100).unwrap_err();
        assert_eq!(err, "选区太小");
    }
}
