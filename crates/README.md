# `crates/` — Rust 后端模块化单体工作区契约

> 所属知识地图：[docs/SITEMAP.md](../docs/SITEMAP.md) · 当前版本：`v0.2.0`

## 1. 目录职责

本目录承载 SmartMediaPlayer 全部后端 Rust 代码（12 个 Cargo Workspace 成员），编译产出两个独立二进制进程：
- **`smp-server`**（主服务与 API 网关，监听 `:8080`）
- **`smp-transcoder`**（内网 FFmpeg 转码与硬件探测守护进程，仅暴露内网 `:8081`）

## 2. 模块边界与严格隔离规则

| Crate | 定位 | 允许依赖 | 禁止跨越的边界 |
| :--- | :--- | :--- | :--- |
| `core` (`smp-core`) | 厂商无关领域模型、统一错误码、AES-256-GCM、SSRF 校验、日志脱敏 | 仅基础三方库 | 不得依赖任何适配器、数据库或 HTTP 路由 |
| `adapters` (`smp-adapters`) | `MediaServerAdapter` 统一契约（18 方法）、分词搜索、文件名编码推断、安全 HTTP 客户端 | `smp-core` | 不得包含任何具体厂商 DTO 或私有路径 |
| `emby` / `jellyfin` / `plex` / `webdav` / `samba` | 五大媒体源独立适配器 | `smp-core`、`smp-adapters` | 严禁适配器之间互相依赖或将厂商原始 JSON 暴露给前端 |
| `playback` (`smp-playback`) | 三级播放决策引擎（Direct Play / Remux / Transcode） | `smp-core` | 必须保持纯函数决策、无网络/磁盘 I/O，不依赖任何厂商格式 |
| `hardware` (`smp-hardware`) | `/dev/dri` 与 NVIDIA 扫描、FFmpeg 单帧编码实测 | `smp-core` | 未经单帧实测验证的硬件不得标记 `verified: true` |
| `storage` (`smp-storage`) | SQLite WAL + SQLx 迁移（`migrations/0001..0004`）、启动 1 行验密、密文凭据持久化 | `smp-core` | 禁止明文落库令牌/密码；不存储原始媒体文件 |
| `transcoder` (`smp-transcoder`) | FFmpeg 结构化参数构造、并发控制、两级回退、`DecodeMode`、字幕提取、内部控制 API | `smp-core`、`smp-hardware` | 严禁 Shell 拼接；严禁接受任意用户传入 FFmpeg 参数；stderr 必须脱敏 |
| `server` (`smp-server`) | Axum `/api/v1/*` 路由、CORS 白名单、可选 `HttpOnly` Cookie 鉴权、按 IP 限流、单会话 `X-Bridge-Token` 桥接、受限文件管理、可选 fframes 扩展桥接 | 除 `smp-transcoder` 外的业务 crate（ADR-0008 解耦） | 不得把上游媒体服务器令牌暴露给浏览器或 FFmpeg `argv`；不得直接编译依赖 `smp-transcoder` |

## 3. 常用验证命令（只读/本地校验）

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
```

## 4. 测试基线与配置说明（`v0.2.0`）
- 当前 Rust 自动化测试共 **53** 个函数（50 单元测试 + 3 端到端集成测试 `crates/server/tests/integration_playback.rs`），在 `--locked` 模式下全通过；
- 所有配置均由环境变量（`.env` / `docker-compose.yml`）单一来源注入（`config/default.toml` 已按 `ADR-0006` 移除）。
