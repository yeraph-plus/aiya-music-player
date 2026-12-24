//! 命令面按域分文件：每域一个模块，`lib.rs` 的 generate_handler
//! 以模块路径引用（`commands::app::app_info`），契约测试取路径末段核对。

pub mod app;
pub mod beets;
pub mod library;
pub mod player;
pub mod playlist;

/* 命令返回形状约定 */

/// 动态 JSON 的别名：用于 settings / ui_state 这类**没有固定形状**的载荷。
///
/// 它们是真正的动态边界（配置项会演化、旧配置要兼容），所以不定义 DTO，
/// 由 UI 侧 zod schema 兜住。写成 `Json` 而不是 `Value` 是为了
/// 在签名上一眼看出"这里是故意的动态"，而不是"还没收口"。
pub(crate) type Json = serde_json::Value;
