//! 命令面按域分文件：每域一个模块，`lib.rs` 的 generate_handler
//! 以模块路径引用（`commands::app::app_info`），契约测试取路径末段核对。

pub mod app;
pub mod beets;
pub mod library;
pub mod player;
pub mod playlist;
