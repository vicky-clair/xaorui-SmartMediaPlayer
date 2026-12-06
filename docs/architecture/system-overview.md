# SmartMediaPlayer 系统架构总览

## 定位与目标
SmartMediaPlayer 是一款独立自托管的局域网 Web 媒体播放器，用于统一连接并播放现有 **Emby、Jellyfin、Plex、WebDAV、Samba (SMB2/SMB3)** 媒体源的内容，并按 [ADR-0002](../adr/0002-jellyfin-and-file-management.md) 与 [ADR-0003](../adr/0003-webdav-samba-and-library-views.md) 提供受限沙箱的文件夹管理及多维排序/详细列表视图能力。

## 架构形态：模块化单体 + 内部转码子系统

```text
+------------------------------------------+
| 浏览器客户端 (Windows 11 Edge / Chrome)  |
| React + TypeScript + Tailwind + Shaka    |
| 原生 <video> / MSE / 客户端硬解探测      |
| 首页轮播 / 6套配色 / 中英日三语          |
| 影院模式 / 网页全屏 / 系统全屏 / 画质调节 |
+--------------------+---------------------+
                     | HTTP (局域网, /api/v1/*)
                     v
+------------------------------------------+
| smart-media-player (Rust + Axum)         |
| - 统一领域模型与安全模块 (smp-core)       |
| - Emby 独立适配器 (smp-emby)             |
| - Jellyfin 独立适配器 (smp-jellyfin)     |
| - Plex 独立适配器 (smp-plex)             |
| - WebDAV 独立适配器 (smp-webdav)         |
| - Samba SMB2/3 适配器 (smp-samba)        |
| - 播放策略决策引擎 (smp-playback)        |
| - SQLite + AES-256-GCM 密文库 (smp-storage)|
| - 受限路径沙箱文件管理器 (file_manager)   |
| - 无凭据音视频/图片/字幕代理              |
| - 可选 fframes 扩展桥接 (fframes_ext)     |
+---------+-----------------------+--------+
          |                       | Docker 私有内部网 (smp-internal)
          | LAN HTTP              | + X-Internal-Token 鉴权
          v                       v
+-------------------+  +---------------------------------------+
| Emby / Jellyfin / |  | smart-media-transcoder (Rust + FFmpeg)|
| Plex 媒体服务器    |  | - Linux DRM/GPU 运行时探测(smp-hardware)|
+-------------------+  | - 任务并发/超时/取消托管               |
                       | - VAAPI/QSV/NVENC + libx264 自动回退  |
                       | - HLS/fMP4 临时分片与 WebVTT 字幕缓存 |
                       +---------------------------------------+
```

## 模块职责边界
- `crates/core`：厂商无关领域实体、统一错误码、AES-256-GCM 凭据加密、SSRF URL 校验与日志脱敏。
- `crates/adapters`：`MediaServerAdapter` 通用接口契约、能力声明及带每跳 SSRF 校验的 HTTP 客户端工厂。
- `crates/emby`：Emby 独立 REST 适配器（认证、库/文件夹浏览、流与字幕解析、元数据修改/删除、扫库、进度回传）。
- `crates/jellyfin`：Jellyfin 独立 REST 适配器（MediaBrowser 鉴权、库/文件夹浏览、流与字幕解析、元数据修改/删除、扫库、进度回传）。
- `crates/plex`：Plex 独立适配器（PIN OAuth + Token 认证、库/文件夹浏览、元数据修改/删除、扫库、时间线回传）。
- `crates/webdav`：WebDAV 独立适配器（RFC 4918 `PROPFIND`/`MOVE`/`DELETE`/HTTP 206 代理与外挂字幕发现）。
- `crates/samba`：Samba (SMB2/SMB3) 无特权独立适配器（`0600` 临时凭据守卫、目录解析、重命名/删除、流式直通与内网桥接转码）。
- `crates/playback`：纯函数式播放策略决策引擎，输出可读解释与机器可读原因码。
- `crates/hardware`：Linux `/dev/dri` 与 NVIDIA GPU 探测，以及单帧 FFmpeg 硬件编码实测验证。
- `crates/storage`：SQLite + SQLx 持久化与版本化迁移（`0001_initial.sql`、`0002_add_jellyfin_server_type.sql`、`0003_add_webdav_samba_server_type.sql`）。
- `crates/transcoder`：结构化 FFmpeg 参数构造器、并发与超时管控、硬件失败自动软解回退、WebVTT 字幕提取缓存。
- `crates/server`：Axum `/api/v1/*` API 网关、无凭据流媒体代理、受限沙箱文件管理器、静态 SPA 托管。
- `apps/web`：React 19 + TypeScript + Vite + Tailwind CSS + Shaka Player 自适应前端。
- `extensions/fframes-studio`：完全隔离的可选 `fframes` 影院片头与音画同步校准渲染工具。
