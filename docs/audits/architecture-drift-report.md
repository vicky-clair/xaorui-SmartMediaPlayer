# SmartMediaPlayer — 架构与文档漂移核查报告（EGM Phase 12）

- **治理阶段**：Phase 12 — Architecture & Documentation Drift Check（**零业务源码与历史文档修改**）
- **核查日期**：2026-12-20
- **核查基线**：`main@a572e7d` + Phase 8 `M0`–`M4`（已于 `192.168.9.165` 完成受控实机容器构建与启动健康核验）
- **分类口径（严格遵循 EGM 五分法）**：
  - `Approved Change`：经 ADR 或用户审批落地的架构/工具链演进；
  - `Unapproved Drift`：实际代码/配置偏离已批准的 `AGENTS.md` 或 ADR 契约且未经审批；
  - `Documentation Drift`：文档陈述滞后于当前已验证的源码或配置事实；
  - `Implementation Gap`：已批准需求/ADR 存在可复现的功能或安全实现缺口（含 Phase 10 `CQR-*` 检出项）；
  - `Unverified`：因环境/推送/样本约束尚未在目标平台实跑验证的项目。

---

## 1. 漂移分类统计总览

| 分类 | 数量 | 核心摘要 |
| :--- | :---: | :--- |
| **`Approved Change`** | **4** | `ADR-0006`/`0007`（`M0`–`M4`）落地、Rust 工具链锁定 `1.91.1`、远端 `192.168.9.165` 容器构建与 VAAPI 启动实测通过 |
| **`Unapproved Drift`** | **5** | 无条件 `/dev/dri` 挂载与硬编码 `LIBVA_DRIVER_NAME=iHD`、`smp-server` 依赖整个 `smp-transcoder`、`smp-hardware` 探测缺超时/`kill_on_drop`、网关/适配器透出原始 `reqwest::Error`、播放创建日志缺客户端能力摘要 |
| **`Documentation Drift`** | **8** | `docs/THIRD-PARTY-LICENSES.md`、`docs/api/openapi.yaml`、`README.md`、4 份 Phase 0 目录 `README.md`、`docs/SITEMAP.md` 及 `apps/web/src/lib/i18n.ts` 陈旧 Plex PIN 文案 |
| **`Implementation Gap`** | **12** | Phase 10 检出并经用户确认留待下一轮统一处理的 `CQR-001`–`CQR-010`、`CQR-015`、`CQR-016` 等真实安全/正确性缺口 |
| **`Unverified`** | **3** | GitHub Actions 远端 CI 实跑、PGS/WebM/AV1 实片浏览器播放矩阵、远端活跃转码/回退下的 `DecodeMode` HUD 目视实测 |

---

## 2. 逐项核查明细

### 2.1 `Approved Change`（4 项 — 正常合规演进）

| ID | 变更内容 | 审批依据 | 实核现状 |
| :--- | :--- | :--- | :--- |
| `DRIFT-AC-01` | `M0`–`M4`（`TASK-001`–`020`）全量落地：转码器脱离 `smp-lan`、`HttpOnly` 管理员 Cookie、软链沙箱、`SafeDnsResolver`、Plex PIN 托管、1 行验密 + 原子 `0o600`、`DecodeMode` + `0004` 迁移、Vitest、Node 22 + `npm ci`、CI 工作流 | `ADR-0006`、`ADR-0007`、Phase 5/6/8 逐里程碑用户批准 | 本地 53 项 Rust + 11 项 Vitest 全通过；`192.168.9.165` 容器构建与健康核验通过 |
| `DRIFT-AC-02` | Rust 工具链统一锁定为 **`1.91.1`**（原 `ADR-0007` 提案写作 `1.90.0`） | `M4` 交付报告披露并经用户批准，已同步 `ADR-0007 §5` | `rust-toolchain.toml`、`ci.yml`、两份 Dockerfile 与本机 `rustc 1.91.1` 100% 一致 |
| `DRIFT-AC-03` | 移除 `TranscodeStatus::Queued` 与 `DecisionReason::HdrRequiresToneMappingOrTranscode`、删除 `config/default.toml` | `ADR-0006 §7`、`ADR-0007 §2-3`（正式修订 `AGENTS.md §11`） | 源码、迁移 `0004`、`AGENTS.md §11` 与 `openapi.yaml` 状态枚举已同步 |
| `DRIFT-AC-04` | `QA-L5-01`（Linux Docker 双容器构建与健康检查）与 `QA-L5-02`（基础 `/api/v1/hardware` VAAPI 探测）于 `192.168.9.165` 完成受控实机启动验证 | 用户于 Phase 11 后显式授权部署 `192.168.9.165` | 双容器 `Up (healthy)`、VAAPI `verified: true`、3 个媒体源解密正常、转码器仅挂载 `smp-internal` |

### 2.2 `Unapproved Drift`（5 项 — 偏离已批准规范，需在下一版本修正）

| ID | 偏离位置 | 违背规范 | 具体偏离说明 | 关联编号 |
| :--- | :--- | :--- | :--- | :---: |
| `DRIFT-UD-01` | `docker-compose.yml:62,67-68`、`docker/transcoder.Dockerfile:48`、`.env.example:31` | `AGENTS.md §10, §14`（无 GPU 须可运行、GPU 透传可选） | 无条件挂载 `/dev/dri:/dev/dri` 导致无 GPU Linux 宿主机启动失败；硬编码 `LIBVA_DRIVER_NAME=iHD` 破坏 AMD `mesa-va-drivers` 自动探测 | `CQR-011` |
| `DRIFT-UD-02` | `crates/server/Cargo.toml:29` | `docs/SITEMAP.md §2.1` & `AGENTS.md §3.1`（网关与转码器仅通过 HTTP 边界通信） | `smp-server` 仅为复用 4 个 serde DTO 直接依赖整个 `smp-transcoder`（间接拉入 `smp-hardware` 与 FFmpeg 参数代码） | `CQR-024` |
| `DRIFT-UD-03` | `crates/hardware/src/lib.rs:298-315` | `AGENTS.md §11`（所有派生媒体子进程必须 `.kill_on_drop(true)` + 超时） | `run_probe_check` / `run_capture` 拉起 `ffmpeg` 探测时未设置超时与 `.kill_on_drop(true)` | `CQR-010` |
| `DRIFT-UD-04` | `crates/server/src/routes.rs:1244,2125` 及 `emby`/`jellyfin`/`plex`/`webdav` 非列表方法 | `AGENTS.md §16, §18`（不向前端暴露原始厂商错误、日志/报错不泄内网凭据 URL） | 直接格式化原始 `reqwest::Error`（包含上游内网 IP/端口/查询串）返回或写入 `warn!` 日志 | `CQR-022` |
| `DRIFT-UD-05` | `crates/server/src/routes.rs:1630-1726` | `AGENTS.md §18`（每次播放尝试须记录客户端能力摘要与失败诊断） | `create_playback_session` 日志缺少客户端能力摘要、`decode_mode`/`fallback_used` 及失败分支结构化日志 | `CQR-033` |

### 2.3 `Documentation Drift`（8 项 — 文档滞后于实码，Phase 13 统一同步）

| ID | 滞后文档 | 精确偏差内容 |
| :--- | :--- | :--- |
| `DRIFT-DD-01` | [docs/THIRD-PARTY-LICENSES.md](../THIRD-PARTY-LICENSES.md) | 仍标注 Rust `1.90.0+` 与 `oven/bun:1.4.4-debian`（实码为 `1.91.1` + `node:22-bookworm-slim`）；漏记 `libx264-164`（GPLv2+）、`vainfo`、`libva-drm2`、`vitest`、`happy-dom`、`tokio-util`、`async-trait` |
| `DRIFT-DD-02` | [docs/api/openapi.yaml](../api/openapi.yaml) | 45/45 路径已存在，但缺失 `smp_admin_session` Cookie 安全方案、`PlaybackSession.{subtitles,audio_tracks}`、`PlaybackDecision.selected_*_stream_index`、7 处路径/查询参数定义及 `409`/`429`/`503` 错误响应 |
| `DRIFT-DD-03` | [README.md](../../README.md) | 仍宣称 Samba 全面免疫 `;`（与 `CQR-001` 中 `del`/`rename`/`get` 漏洞矛盾）；未补充 `SMP_ADMIN_TOKEN` Cookie 解锁流、`DecodeMode` 诊断、Vitest 测试命令及 Rust `1.91.1`/Node 22 要求 |
| `DRIFT-DD-04` | [crates/README.md](../../crates/README.md) | 保留 Phase 0 快照数据：写 `migrations/0001..0003`（实为 `0001..0004`）、`37` 个 Rust 测试（实为 `53`）、提及已删除的 `config/default.toml` |
| `DRIFT-DD-05` | [apps/web/README.md](../../apps/web/README.md) | 保留 Phase 0 快照数据：写「无自动化测试框架」「`noUnusedLocals/Parameters` 为 `false`」、未收录 `AdminUnlockModal.tsx` 与 `ErrorBoundary.tsx`（实已接入 Vitest 11 测并开启严格未使用检查） |
| `DRIFT-DD-06` | [docker/README.md](../../docker/README.md) | 保留 Phase 0 快照数据：仍写 `oven/bun:1.4.4-debian`、Rust `1.90.0` 及复制 `config/default.toml`（实已切换为 `node:22-bookworm-slim` + `npm ci` + Rust `1.91.1` 并移除 `default.toml`） |
| `DRIFT-DD-07` | [docs/README.md](../README.md) & [docs/SITEMAP.md](../SITEMAP.md) | `docs/README.md` 仍写 `adr/0001–0005`、`openapi.yaml` 36 路由与「待逐阶段审批生成」；`docs/SITEMAP.md` 为 Phase 0 历史基线快照（建议在下一版本升级为现行拓扑视图或明确加注历史归档标记） |
| `DRIFT-DD-08` | `apps/web/src/lib/i18n.ts:721,734,1084,1096,1445,1457` | `servers.pinSuccess` 与 `servers.plexTokenPlaceholder` 仍宣称 Plex PIN 授权后会自动填入浏览器输入框（实际已在 `M1` 改为后端托管零下发） |

### 2.4 `Implementation Gap`（12 项 — 已批准设计存在实核实现缺口）

均由 Phase 10 独立审查源码实核并经用户决定统一并入下一轮迭代修复（详见 [code-quality-report.md](./code-quality-report.md)）：
1. **`CQR-001` (`Critical`)**：`SambaAdapter` `smbclient -c` 未过滤 `;` 与通配符（OS 命令注入与通配符删除）；
2. **`CQR-002` (`High`)**：`proxy_hls_file` 与 `fetch_job_file` 未校验 `{filename}` 单段白名单（内部转码路径穿越）；
3. **`CQR-003` (`High`)**：`optional_admin_auth` 与 `/auth/status` 对头令牌缺少按 IP 限流；
4. **`CQR-004` (`High`)**：重定向策略、`SafeDnsResolver` 与 Samba 校验漏生产回环/内部主机 SSRF 防护；
5. **`CQR-005` (`High`)**：`capabilities.ts:134-135` 分数 DPI/缩放产生浮点 `max_width`/`max_height` 触发 `422`；
6. **`CQR-006` (`High`)**：`ServersPanel.tsx:400` `required` 属性阻断 Plex PIN 授权保存；
7. **`CQR-007` (`High`)**：`ServersPanel.tsx:426-464` 错误框误渲染重复 WebDAV/Samba 表单；
8. **`CQR-008` (`High`)**：`AdminUnlockModal`/`ErrorBoundary` 引用未定义 `.smp-accent-bg`/`.smp-text-muted`/`.smp-border` 致浅色主题按钮隐形；
9. **`CQR-009` (`High`)**：`get_playback_session` 持 `sessions.read().await` 跨 60s 转码器网络请求；
10. **`CQR-010` (`High`)**：`FframesExtension::render_temp_intro` 绕过 `render_semaphore`；`/hardware/refresh` 无限流；
11. **`CQR-015` / `CQR-016` (`Medium`)**：`AppSettings.max_transcode_height` 被默认 `client_caps.max_height` 覆盖失效；文本字幕硬烧录与前置 `-ss` 联用时 PTS 归零错位；
12. **`CQR-012`–`CQR-014` / `CQR-017`–`CQR-023` (`Medium`)**：上游 ID 路径穿越、直连流缺 `nosniff`/CSP、`App.tsx` 中断加载更多锁死 `loadingMore`、Range 后缀解析错误、优雅 `SIGTERM` 停机缺失、`.dockerignore` 漏 `media/` 与 `.env.*`、`SMP_ALLOW_LOOPBACK_UPSTREAM` 未经 Compose 透传等。

### 2.5 `Unverified`（3 项 — 待目标环境补验）

| ID | 未验证项 | 原因与补验路径 |
| :--- | :--- | :--- |
| `DRIFT-UV-01` | `.github/workflows/ci.yml` 在 GitHub Actions 远端 Runner 实跑（`QA-L5-03`） | 尚未获授权 `git commit`/`git push` 至 GitHub；推送后自动触发验证 |
| `DRIFT-UV-02` | PGS 图形字幕、WebM (VP9+Opus)、AV1 真实媒体样本浏览器播放矩阵（`QA-L5-04`） | 暂无对应实片样本；具备样本后在 `192.168.9.165` 补测并更新 `playback-matrix.md` |
| `DRIFT-UV-03` | 远端 `192.168.9.165` 活跃转码与硬件回退场景下播放器诊断 HUD `DecodeMode` 实时目视核验 | 容器已启动并通过 `/api/v1/hardware` 探测，正交由用户在浏览器端开展实机播放测试 |
