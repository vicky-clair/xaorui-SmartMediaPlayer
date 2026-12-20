# 第三方依赖与许可证清单

按照 `AGENTS.md` 第 19 节要求，记录本项目核心工具链、系统依赖与主要开源组件许可信息。

## 工具链与运行时版本基线

| 组件 | 版本 / 来源 | 许可证 | 说明 |
|---|---|---|---|
| Rust Toolchain | `1.91.1` (Edition 2021，由 `rust-toolchain.toml` 锁定) | MIT / Apache-2.0 | 后端工作区构建（`Cargo.lock` 已锁定） |
| Node.js | `node:22-bookworm-slim` + `npm ci` | MIT | 前端 TypeScript/Vite 构建（与 CI 共享 `apps/web/package-lock.json`） |
| Debian Runtime | `debian:bookworm-slim` | DFSG 开源许可 | 非 root 容器基础运行环境 |
| FFmpeg / FFprobe | Debian `main` 官方包 | GPLv2+ / LGPLv2.1+ | 开源构建，**未启用 `--enable-nonfree` 组件** |
| `libx264-164` | Debian `main` 官方包 | GPLv2+ | 主服务容器可选支持挂载的 `fframes-studio` 二进制运行依赖 |
| `smbclient` | Debian `main` 官方包 (Samba) | GPLv3+ | 用于非 root 容器内无特权访问 SMB2/SMB3 网络共享 |
| `intel-media-va-driver` / `vainfo` / `libva-drm2` | Debian `main` 官方包 | MIT / BSD-3-Clause | 开源 Intel VAAPI 驱动与探测组件（不含闭源 non-free 固件） |
| `mesa-va-drivers` | Debian `main` 官方包 | MIT | 开源 AMD / 通用 VAAPI 驱动 |

## 核心后端 Rust 依赖（详见 `Cargo.lock`）
- **Axum / Tokio / Tokio-Util / Tower / Hyper / Reqwest / Async-Trait**：MIT / Apache-2.0
- **SQLx (SQLite)**：MIT / Apache-2.0（内嵌 SQLite 为 Public Domain）
- **Serde / Serde JSON / Chrono / UUID / Url / Tracing / Thiserror / Anyhow**：MIT / Apache-2.0
- **AES-GCM / SHA2 / Rand / Base64 / Hex**：MIT / Apache-2.0
- **Rustls / WebPKI-Roots**：Apache-2.0 / ISC / MIT

## 核心前端依赖（详见 `apps/web/package-lock.json`）
- **React / React DOM**：MIT
- **Shaka Player**：Apache-2.0
- **Tailwind CSS / Vite / TypeScript**：MIT / Apache-2.0
- **Lucide React**：ISC
- **Vitest / Happy-DOM**（仅 `devDependencies`，不进入运行时镜像）：MIT

## 可选扩展（默认隔离，不进入生产核心镜像）
- **`extensions/fframes-studio`**（`fframes 1.4.3-rc.4`）：独立编译并按需只读挂载于 `/app/extensions`，遵循其各自开源及 FFmpeg 链接许可；移除该扩展不影响 SmartMediaPlayer 任何核心播放与上传转码功能。
