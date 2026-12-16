//! kn-render: 灰度与彩色位图、几何、文字与图片绘制。
//!
//! 约定:
//! - 灰度底图为 L8，0 = 黑，255 = 白。彩色图像额外保存 RGB。
//! - 所有绘制函数都裁剪到位图边界, 越界坐标不会 panic。
//! - 本 crate 不依赖平台, 全部可在主机上单测。

mod bitmap;
mod geom;
pub mod image;
mod text;

pub use bitmap::Bitmap;
pub use geom::{Point, Rect};
pub use image::{
    decode_color, decode_gray, height_bucket, ImageError, HEIGHT_BUCKETS,
};
pub use text::{
    bold_strokes, decode_woff2, FontId, FontStore, FxHasher, FxMap, GlyphCache, GlyphStats,
    LineMetrics, Synth, TextError, TextStyle,
};
