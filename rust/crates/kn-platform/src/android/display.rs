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
                let x = r.x as usize;
                let dst = y * stride + 4 * x;
                let output = &mut pixels[dst..dst + 4 * r.w as usize];
                if let Some([red, green, blue]) = frame.rgb_row(y as u32) {
                    for (i, rgba) in output.chunks_exact_mut(4).enumerate() {
                        rgba.copy_from_slice(&[red[x + i], green[x + i], blue[x + i], 255]);
                    }
                } else {
                    let row = &frame.row(y as u32)[x..x + r.w as usize];
                    for (&gray, rgba) in row.iter().zip(output.chunks_exact_mut(4)) {
                        rgba.copy_from_slice(&[gray, gray, gray, 255]);
                    }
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
