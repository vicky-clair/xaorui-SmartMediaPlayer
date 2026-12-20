# ADR-0007：转码可观测性、状态码透传、HDR 直通策略与前后端质量门禁

- **状态**：`Accepted & Verified (M2–M4 Implemented)`（经 EGM Phase 4 独立审查与 Phase 5 用户批准收敛锁定，Phase 8 `M2`/`M3`/`M4` 已全部实施并通过本地全量 CI 等价验证）
- **日期**：2026-12-15
- **修订关系**：Supersedes / Amends `AGENTS.md §11`（移除未使用的 `TranscodeStatus::Queued` 状态，明确超并发采用快速 `409 Conflict` 拒载而非排队状态机）
- **关联需求与决议**：`REQ-F-015`、`REQ-F-016`、`REQ-OPS-002`–`006`；`OQ-003=A`、`OQ-004=A`、`OQ-008=A`、`OQ-009=A`、`OQ-010=A`；[review-resolution.md](../audits/review-resolution.md)（`GFR-001`、`GFR-006`、`GFR-007`、`GFR-014`、`GFR-015`、`GFR-018`、`GFR-019`）

## 背景（Context）

1. **硬件可观测性与持久化缺口（`GFR-007`）**：当前 `TranscodeJob` 仅暴露 `active_acceleration` 与 `fallback_used`，无法区分全链路 VAAPI 与混合 VAAPI；SQLite `transcode_jobs` 为关系列式表（无 `decode_mode` 列），且 `VideoPlayer.tsx` 诊断面板仅消费 `PlaybackSession` 从不调用 `/api/v1/transcodes`，拿不到 `decode_mode` 与实时 `fallback_used`。
2. **网关状态码吞并缺陷（`GFR-006`）**：`TranscoderClient` 将转码服务返回的 `400`/`403`/`404`/`409` 全部包装为 `AppError::Transcoder`（`502 Bad Gateway`），破坏了 `409 Conflict` 并发拒载与 `403 Forbidden` 取消归属语义。
3. **无效 HDR 开关与死枚举（`GFR-001`）**：FFmpeg 转码管线当前未包含 HDR→SDR 色调映射滤镜，且 15W Intel Celeron N5095A 无法实时运行 4K 软件色调映射；引入空开关 `force_hdr_tonemap` 只会导致 10-bit HDR 被硬压成发灰 8-bit SDR。
4. **模型与工具链漂移（`GFR-007`、`GFR-014`、`GFR-015`、`GFR-018`）**：`TranscodeStatus::Queued` 从未使用但 `storage/src/lib.rs:222` 仍保留 `"queued"` 兜底；CI（Node 22 + `npm ci`）与 Docker（`oven/bun:1.4.4` 无 `bun.lock`）前端运行时分裂；`capabilities.ts` 未针对 fMP4 封装校验 `MediaSource.isTypeSupported`；前端缺少自动化测试、`ErrorBoundary`、`AbortController` 与 CI 门禁。

## 决策（Decision — Accepted & Implemented in Phase 8 M2–M4）

### 1. `DecodeMode` 全链路可观测与 SQLite 列迁移（`GFR-007` 方案 A，Phase 8 `M2`）
- 在 `crates/core/src/models.rs` 定义 `DecodeMode`（`#[derive(Default)]`）：`remux_copy`、`full_hw`、`hybrid_cpu_decode`、`#[default] software`：
  - `Remux` → `remux_copy`；全链路 VAAPI → `full_hw`；混合 VAAPI / QSV / NVENC（CPU 解码 + GPU 编码）→ `hybrid_cpu_decode`；`libx264` 软编 → `software`。
- 在 `TranscodeJob` 增加 `#[serde(default)] pub decode_mode: DecodeMode`（保障 HTTP JSON 滚动兼容），并新增 SQLite 迁移 `crates/storage/migrations/0004_transcode_decode_mode.sql`：
  - `ALTER TABLE transcode_jobs ADD COLUMN decode_mode TEXT NOT NULL DEFAULT 'software';`
  - `UPDATE transcode_jobs SET status = 'expired' WHERE status = 'queued';`
  - 更新 `Storage::upsert_transcode_job` 持久化 `decode_mode`，并将 `crates/storage/src/lib.rs:222` 的默认状态兜底从 `"queued"` 修正为 `"preparing"`。
- 在 `PlaybackSession`（及前端 `types.ts`）增加 `#[serde(default, skip_serializing_if = "Option::is_none")] pub decode_mode: Option<DecodeMode>` 与 `#[serde(default)] pub fallback_used: bool`：在 `create_playback_session` 与 `get_playback_session` 实时同步转码作业的 `active_acceleration`、`decode_mode` 与 `fallback_used`；前端 `api.ts` 暴露 `getPlaybackSession(sessionId)`，`VideoPlayer.tsx` 诊断面板打开时刷新一次以展示真实运行态。
- 同步补齐 `docs/api/openapi.yaml` 中 `TranscodeJob` 缺失的 `target`、`pid` 与新增的 `decode_mode` 字段（`GFR-019`）。

### 2. HDR 客户端直通优先策略与死枚举清理（`GFR-001` 方案 A，Phase 8 `M2`）
- **不引入**无色调映射滤镜支撑的 `AppSettings.force_hdr_tonemap` 开关。
- 从 `DecisionReason` 移除未使用的死枚举 `HdrRequiresToneMappingOrTranscode`（若未来通过独立 ADR 引入经实测的硬件/OpenCL 色调映射滤镜，再成套引入开关、滤镜链与原因码）。
- 在 `docs/architecture/playback-pipeline.md` 明确记录：HDR 片源默认保持 Direct Play / fMP4 Remux 直通，由 Windows 11 DWM + Edge/Chrome 等客户端浏览器与显卡驱动执行原生 GPU 色调映射。

### 3. 移除 `TranscodeStatus::Queued` 与修复 `TranscoderClient` 状态码透传（`GFR-006`、`GFR-007`，Phase 8 `M2`）
- 从 `TranscodeStatus` 移除未使用的 `Queued` 变体，清理 `crates/transcoder/src/manager.rs:277,675,757` 中 3 处匹配分支及 `docs/api/openapi.yaml:582` 枚举定义（正式修订 `AGENTS.md §11`）。
- 在 `crates/server/src/transcoder_client.rs` 为 `start_job`、`cancel_job`、`extract_subtitle_vtt`、`render_studio_clip`、`get_job`、`fetch_job_file` 统一增加上游错误状态码透传：解析 `ErrorResponse.message`（回退原正文），精确映射 `400 -> AppError::BadRequest`、`403 -> AppError::Forbidden`、`404 -> AppError::NotFound`、`409 -> AppError::Conflict`，仅网络故障或 `5xx` 映射为 `AppError::Transcoder`（`502`）。

### 4. 前端工程化、fMP4 MSE 探测与测试基线（`GFR-014`、`GFR-015`、`GFR-018`，Phase 8 `M3`）
- 仅在 `apps/web` 的 `devDependencies` 引入 MIT 许可的 `vitest` + `happy-dom`，新增 `apps/web/vitest.config.ts`（`environment: 'happy-dom'`），`package.json` 添加 `"test": "vitest run"`（CI 与本地验证均以 `CI=true` 执行），测试文件使用显式 `import { describe, it, expect, vi } from 'vitest'` 覆盖 `vtt.ts`、`capabilities.ts`、`api.ts`、`theme.ts`。
- 在 `apps/web/tsconfig.json` 开启 `noUnusedLocals: true` 与 `noUnusedParameters: true` 并清理存量未用标识符。
- **`capabilities.ts` 精确 fMP4 MSE 探测（`GFR-015`）**：在 `VIDEO_PROBES` 为 fMP4 Remux 编码显式配置 `mseMime`（`hevc` → `video/mp4; codecs="hvc1.1.6.L120.90"`、`av1` → `video/mp4; codecs="av01.0.08M.08"`、`vp9` → `video/mp4; codecs="vp09.00.41.08"`）；当 `supports_mse === true` 时，`hevc`/`av1` 要求 `supported && MediaSource.isTypeSupported(mseMime)`，`vp9` 要求 `supported && (MediaSource.isTypeSupported(mseMime) || MediaSource.isTypeSupported(probe.mime))`（避免误伤原生 WebM DirectPlay）；导出 `resetCapabilitiesCache()` 供单元测试重置缓存。
- **单一 `AbortController` 请求取消（`GFR-018`）**：去掉冗余 `requestEpochRef`，仅使用 `AbortController`（发新请求前同步 `prevController.abort()`，在 `then`/`catch`/`finally` 检查 `ctrl.signal.aborted` 并静默忽略 `isAbortError(err)`），为 `api.ts` 的 `listLibraries`、`listMedia`、`listFiles`、`getMediaDetail` 透传 `signal?: AbortSignal`。
- **React `ErrorBoundary`（`GFR-018`）**：新增支持 `title?`、`retryLabel?`、`onReset?` props 与 `zh`/`en`/`ja` 三语键的 `ErrorBoundary`，包裹播放器、文件管理、工坊与主视图。
- 暂不拆分 `VideoPlayer.tsx`（2,197 行）与 `App.tsx`（1,613 行），列入 Phase 13 后续版本迭代。

### 5. 前端运行时统一、CI 门禁与 Mock Transcoder 集成测试（`GFR-014` 方案 A，Phase 8 `M4`）
- **统一前端构建运行时**：将 `docker/app.Dockerfile` Stage 1 从 `oven/bun:1.4.4-debian` 切换为 `node:22-bookworm-slim` + `npm ci && npm run build`，与 GitHub Actions CI 100% 共享锁定的 `apps/web/package-lock.json`，彻底消除构建期版本漂移。
- 新增 `rust-toolchain.toml`（锁定 `1.91.1` + `rustfmt`/`clippy` 组件，与本机开发环境、两份 Dockerfile 及 CI 保持 100% 一致）。
- 新增 `.github/workflows/ci.yml`：Rust 任务执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets`；Web 任务在 Node 22 下执行 `npm ci`、`npm run lint`、`CI=true npm test`、`npm run build`。
- 在 `crates/server/tests/integration_playback.rs` 补充 Mock Transcoder 集成测试，覆盖 Remux、Transcode + 两级回退与 `decode_mode`、`409 Conflict` 并发超限、取消归属（`400`/`403`/`200`）、CORS 白名单与 SSRF。

## 权衡（Trade-offs）

- **优点**：消除虚假 HDR 开关误导与 `TranscoderClient` 状态码吞并 Bug；全链路可观测性与播放器 HUD 数据打通；CI 与生产 Docker 前端依赖 100% 一致。
- **代价**：`apps/web` 新增开发期 `vitest`/`happy-dom` 依赖（仅 `devDependencies`，不进入运行时容器镜像）；`VideoPlayer.tsx`/`App.tsx` 结构拆分顺延至 Phase 13。
