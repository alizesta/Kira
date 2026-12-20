//! Pure coordinate mapping for UIA/screen/frame grounding.
//! All rectangles use physical virtual-screen pixels and half-open bounds.
pub const BASE_DPI: u32 = 96;

pub fn to_physical(v: i32, dpi: u32) -> i32 {
    let dpi = if dpi == 0 { BASE_DPI } else { dpi };
    ((i64::from(v) * i64::from(dpi) + i64::from(BASE_DPI) / 2) / i64::from(BASE_DPI)) as i32
}

pub fn to_logical(v: i32, dpi: u32) -> i32 {
    let dpi = if dpi == 0 { BASE_DPI } else { dpi };
    ((i64::from(v) * i64::from(BASE_DPI) + i64::from(dpi) / 2) / i64::from(dpi)) as i32
}

/// Physical virtual-screen rectangle. right and bottom are exclusive; left/top may be negative.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScreenRect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }

impl ScreenRect {
    pub fn is_valid(self) -> bool { self.right > self.left && self.bottom > self.top }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PixelPoint { pub x: u32, pub y: u32 }

/// Reversible affine mapping between a captured frame and its physical screen rectangle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameTransform { screen: ScreenRect, frame_width: u32, frame_height: u32 }

impl FrameTransform {
    pub fn new(screen: ScreenRect, frame_width: u32, frame_height: u32) -> Option<Self> {
        (screen.is_valid() && frame_width > 0 && frame_height > 0).then_some(Self { screen, frame_width, frame_height })
    }
    pub fn screen_rect(&self) -> ScreenRect { self.screen }
    pub fn frame_size(&self) -> (u32, u32) { (self.frame_width, self.frame_height) }

    /// Map an absolute virtual-screen point to frame pixels; reject points outside the capture.
    pub fn screen_to_frame(&self, x: i32, y: i32) -> Option<PixelPoint> {
        if x < self.screen.left || x >= self.screen.right || y < self.screen.top || y >= self.screen.bottom { return None; }
        let sw = i128::from(self.screen.right) - i128::from(self.screen.left);
        let sh = i128::from(self.screen.bottom) - i128::from(self.screen.top);
        let dx = i128::from(x) - i128::from(self.screen.left);
        let dy = i128::from(y) - i128::from(self.screen.top);
        Some(PixelPoint {
            x: (dx * i128::from(self.frame_width) / sw) as u32,
            y: (dy * i128::from(self.frame_height) / sh) as u32,
        })
    }

    /// Map a frame pixel to the corresponding absolute screen pixel (pixel centre).
    pub fn frame_to_screen(&self, point: PixelPoint) -> Option<(i32, i32)> {
        if point.x >= self.frame_width || point.y >= self.frame_height { return None; }
        let sw = i128::from(self.screen.right) - i128::from(self.screen.left);
        let sh = i128::from(self.screen.bottom) - i128::from(self.screen.top);
        let xo = ((i128::from(point.x) * 2 + 1) * sw) / (i128::from(self.frame_width) * 2);
        let yo = ((i128::from(point.y) * 2 + 1) * sh) / (i128::from(self.frame_height) * 2);
        Some((i32::try_from(i128::from(self.screen.left) + xo).ok()?, i32::try_from(i128::from(self.screen.top) + yo).ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_150_percent_and_round_trips() {
        assert_eq!(to_physical(100, 144), 150);
        assert_eq!(to_logical(150, 144), 100);
        assert_eq!(to_physical(40, 120), 50);
        assert_eq!(to_physical(7, 0), 7);
    }
    #[test]
    fn maps_negative_origin_and_scaled_capture() {
        let t = FrameTransform::new(ScreenRect { left: -1920, top: -200, right: 0, bottom: 880 }, 960, 540).unwrap();
        let p = t.screen_to_frame(-960, 340).unwrap();
        assert_eq!(p, PixelPoint { x: 480, y: 270 });
        assert_eq!(t.frame_to_screen(p), Some((-959, 341)));
        assert_eq!(t.screen_to_frame(-1920, -200), Some(PixelPoint { x: 0, y: 0 }));
        assert_eq!(t.screen_to_frame(0, 0), None);
        assert_eq!(t.screen_to_frame(-1921, 0), None);
        assert_eq!(t.frame_to_screen(PixelPoint { x: 960, y: 0 }), None);
    }
    #[test]
    fn rejects_invalid_screen_or_frame_dimensions() {
        assert!(FrameTransform::new(ScreenRect { left: 0, top: 0, right: 0, bottom: 1 }, 1, 1).is_none());
        assert!(FrameTransform::new(ScreenRect { left: 0, top: 0, right: 1, bottom: 1 }, 0, 1).is_none());
        assert!(FrameTransform::new(ScreenRect { left: 0, top: 0, right: 1, bottom: 1 }, 1, 0).is_none());
    }
}
