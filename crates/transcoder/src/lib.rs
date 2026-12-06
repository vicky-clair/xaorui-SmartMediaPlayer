//! SmartMediaPlayer 内部转码子系统库模块（smp-transcoder）：
//! 提供受控 FFmpeg 参数构造器、并发与软解回退任务管理器，以及仅内网可访问的控制 API。

pub mod api;
pub mod ffmpeg_args;
pub mod manager;
