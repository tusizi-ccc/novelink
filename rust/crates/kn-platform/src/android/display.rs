//! Submit all changed regions with one Android Bitmap lock and one View invalidation.
use super::bridge;
use kn_render::{Bitmap, Rect};

pub fn present(frame: &Bitmap, regions: &[Rect]) -> bool {
    if regions.is_empty() {
        return true;
    }
    let written = bridge::with_target_pixels(|pixels, width, height| {
        if (width, height) != (frame.width(), frame.height()) {
            return false; // A resize is queued by the View that owns this Bitmap.
        }
        let stride = pixels.len() / height as usize;
        if stride < width as usize * 4 {
            return false;
        }
        for region in regions {
            let Some(r) = region.intersect(&frame.bounds()) else { continue };
            for y in r.y as usize..r.bottom() as usize {
                let src = y * frame.stride() + r.x as usize;
                let dst = y * stride + 4 * r.x as usize;
                let row = &frame.data()[src..src + r.w as usize];
                let output = &mut pixels[dst..dst + 4 * row.len()];
                for (&gray, rgba) in row.iter().zip(output.chunks_exact_mut(4)) {
                    rgba.copy_from_slice(&[gray, gray, gray, 255]);
                }
            }
        }
        true
    }).unwrap_or(false);
    if written {
        bridge::request_render();
    }
    written
}
