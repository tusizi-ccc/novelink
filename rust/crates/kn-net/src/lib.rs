//! Novelink 使用的 KinNovel HTTP/TLS 基础设施，不包含轻书架 SignalR/会话。
pub mod dns;
mod ech;
pub mod error;
pub mod gzip;
pub mod health;
pub mod http;
mod pool;
pub mod rate_limit;
pub mod stream;
pub mod turn;
pub use error::NetError;
