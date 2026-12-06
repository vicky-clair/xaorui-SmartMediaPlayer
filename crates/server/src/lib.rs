//! SmartMediaPlayer 主服务库模块导出：
//! 包含 HTTP API 路由、全局运行态、转码客户端、受限沙箱本地文件管理器及可选 fframes 影院工坊扩展。

pub mod fframes_ext;
pub mod file_manager;
pub mod routes;
pub mod state;
pub mod transcoder_client;
