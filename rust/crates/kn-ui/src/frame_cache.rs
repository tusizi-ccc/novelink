//! Software copy of the pixels last submitted to the Android View.
use kn_render::{Bitmap, Rect};

pub(crate) struct FrameCache {
    screen: Bitmap,
    valid: bool,
}

impl FrameCache {
    pub fn new(width: u32, height: u32) -> Self {
        Self { screen: Bitmap::new(width, height, 255), valid: false }
    }

    pub fn invalidate(&mut self) {
        self.valid = false;
    }

    pub fn screen(&self) -> &Bitmap {
        &self.screen
    }

    fn changes(&self, frame: &Bitmap) -> Vec<Rect> {
        if self.valid {
            frame.diff_regions(&self.screen, 32, 4)
        } else {
            vec![frame.bounds()]
        }
    }

    fn commit(&mut self, frame: &Bitmap, regions: &[Rect]) {
        if self.screen.is_color() && !frame.is_color() {
            // 全部脏区已提交。返回纯文字页时释放不再需要的颜色平面。
            self.screen.clone_from(frame);
        } else {
            for &rect in regions {
                self.screen.blit(frame, rect, rect.x, rect.y);
            }
        }
        self.valid = true;
    }

    pub fn submit(&mut self, frame: &Bitmap) {
        let regions = self.changes(frame);
        if kn_platform::present(frame, &regions) {
            self.commit(frame, &regions);
        } else {
            self.invalidate();
        }
    }

    pub fn press(&mut self, rect: Rect, radius: u32) -> Option<Rect> {
        if !self.valid {
            return None;
        }
        let rect = rect.intersect(&self.screen.bounds())?;
        self.screen.invert_rounded(rect, radius);
        Some(rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_size_new_android_bitmap_needs_every_pixel() {
        let mut cache = FrameCache::new(80, 100);
        let frame = Bitmap::new(80, 100, 255);
        assert_eq!(cache.changes(&frame), vec![frame.bounds()]);
        cache.commit(&frame, &[frame.bounds()]);
        assert!(cache.changes(&frame).is_empty());
        cache.invalidate();
        assert_eq!(cache.changes(&frame), vec![frame.bounds()]);
    }

    #[test]
    fn a_press_is_removed_by_the_next_frame() {
        let mut cache = FrameCache::new(80, 100);
        let frame = Bitmap::new(80, 100, 255);
        let rect = Rect::new(10, 20, 30, 30);
        assert!(cache.press(rect, 3).is_none());
        cache.commit(&frame, &[frame.bounds()]);
        assert_eq!(cache.press(rect, 3), Some(rect));
        let diff = cache.changes(&frame);
        assert!(!diff.is_empty());
        cache.commit(&frame, &diff);
        assert_eq!(cache.screen().data(), frame.data());
    }
}
