# SmartMediaPlayer 技术调研与许可审计报告（EGM Phase 2）

> **治理模式**：EGM Mode B — **Phase 2（技术调研与风险评估）**  
> **输入基线**：已获批的 `OQ-001`–`OQ-010`（全部按推荐方案锁定）与 [docs/SITEMAP.md](../SITEMAP.md)（`main@a572e7d`）  
> **文档日期**：2026-12-15  
> **诚实标注约定**：凡尚未在目标主机（Debian 13 / N5095A）或本地实际运行验证的性能/兼容性假设，一律显式标注 **`Unverified`**；本阶段**零源码与依赖清单修改**。

---

## 1. 调研范围与目标

围绕 Phase 1 已锁定的 10 项治理与加固决策（`OQ-001`–`OQ-010`），对关键技术实现方案、第三方依赖许可、兼容性约束与性能影响进行调研，为 Phase 3（正式架构/ADR 更新）与 Phase 6（任务拆解）提供可验证的工程依据。

---

## 2. 核心技术领域调研

### 2.1 按 IP 独立限流与 DNS 重绑定 SSRF 防护（`OQ-007` / `REQ-SEC-008`, `REQ-SEC-010`）

1. **按 IP 独立限流**
   - **现状**：`crates/server/src/state.rs:35-66` 实现了纯内存 `RateLimiter`（`Mutex<VecDeque<Instant>>`），全局共享单一 `20 req / 60s` 桶，仅应用于 `/servers/test` 与 `POST /servers`。
   - **技术要点**：
     - Axum 0.8 支持 `axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>())`，通过 `ConnectInfo<SocketAddr>` 提取真实对端 IP，无需信任易被伪造的 `X-Forwarded-For`（除非显式配置 `SMP_TRUST_PROXY=true`）。
     - 局域网家庭场景并发客户端通常 ≤ 20 台设备，采用 `Arc<Mutex<HashMap<IpAddr, VecDeque<Instant>>>>`（超 1,024 桶时惰性清理过期桶）即可实现零新增依赖、O(1) 均摊耗时的按 IP 独立滑动窗口限流；支持按操作类别配置独立策略（认证/测试 `20/60s`、文件删除/写操作 `30/60s`、工坊上传渲染 `6/60s`、播放会话创建 `30/60s`）。
     - 在 Axum `oneshot` 单元测试中不存在真实 `SocketAddr`，需安全回退至 `IpAddr::V4(Ipv4Addr::LOCALHOST)` 或使用 `Option<ConnectInfo<SocketAddr>>`，避免破坏现有测试。
2. **DNS 解析后 IP 复核（防 DNS 重绑定）**
   - **现状**：`crates/core/src/security.rs:validate_server_url` 仅对字面 IP 和元数据域名做静态校验；若攻击者控制域名 `evil.example` 解析到 `169.254.169.254`，首次 URL 解析阶段无法感知。
   - **技术要点**：
     - `reqwest 0.12`（已在 `Cargo.toml` 中使用）支持通过 `ClientBuilder::dns_resolver(Arc<dyn reqwest::dns::Resolve>)` 注入自定义异步 DNS 解析器。
     - 自定义 `SafeDnsResolver` 调用 `tokio::net::lookup_host((name.as_str(), 0))` 获取真实 `SocketAddr` 列表，逐一通过 `smp_core::is_blocked_metadata_ip(addr.ip())`（含 IPv4-mapped/compatible IPv6 归一化）过滤；若任意解析结果为云元数据/链路本地地址（或全部被过滤）则直接拒绝连接；通过校验后将**同一次解析得到的 IP 直接交由 reqwest 建连**，天然同时封堵 DNS 隐式 SSRF 与 TOCTOU DNS 重绑定。
     - **实测状态**：`reqwest 0.12` 的 `dns_resolver` trait 签名与 `tokio::net::lookup_host` 组合在本地与容器内的运行表现待 Phase 8 实现后单测验证（**`Unverified`**）。

### 2.2 内部令牌 Fail-Closed、主密钥原子 `0600` 创建与指纹防丢（`OQ-006` / `REQ-SEC-007`, `REQ-SEC-009`）

1. **`SMP_INTERNAL_TOKEN` 启动门禁**
   - `crates/server/src/main.rs` 与 `crates/transcoder/src/main.rs` 均在启动最早期校验 `SMP_INTERNAL_TOKEN`。
   - 判定为不安全的情形：未设置、空字符串、长度 `< 16`、或等于已知占位值（`"change-me-in-env-file"`、`"smp-dev-internal-token"`）。
   - 若同时未显式设置 `SMP_ALLOW_DEV_TOKEN=1`，则输出清晰中文/英文诊断错误并立即返回 `Err(...)` 终止启动；远端 `192.168.9.165` 实机 `.env` 此前已配置随机强令牌，升级零破坏性。
2. **主密钥原子 `0600` 写入（消除 umask 权限窗口）**
   - 当前 `main.rs:90-97` 先 `tokio::fs::write` 再 `set_permissions(0o600)`，在极短时间窗口内文件受进程 `umask` 影响可能为 `0644`。
   - 在 Unix 上通过 `tokio::fs::OpenOptions::new().write(true).create_new(true).mode(0o600)`（`std::os::unix::fs::OpenOptionsExt`）可在内核 `open(2)` 系统调用阶段原子创建 `0600` 文件，彻底消除竞态窗口且零新依赖。
3. **主密钥指纹防静默丢失**
   - 对派生后的密钥计算不可逆指纹：`hex(SHA-256("smp-key-fingerprint-v1:" || derived_key))[..16]`。
   - 在 SQLite `app_settings`（或新增轻量 `app_meta` 键值表，经版本化迁移 `0004_app_meta_key_fingerprint.sql`）持久化首次生成的指纹；每次启动比对：
     - 若表内无指纹（老库升级）且存在已加密服务器：先尝试解密首条记录确认密钥匹配后回填指纹；
     - 若表内已有指纹且与当前密钥不一致：立即 `error!` 并拒绝启动（防止静默无法解密或覆盖旧库），提示用户恢复原 `config/secret.key` / `SMP_MASTER_KEY`。

### 2.3 Plex PIN 令牌后端托管（`OQ-005` / `REQ-SEC-006`）

- **现状**：`GET /api/v1/servers/plex/pin/{pin_id}` 直接将 `PlexPinResponse { auth_token: Some(...) }` 返回给浏览器，`ServersPanel.tsx` 收到后再将其塞入 `POST /api/v1/servers` 请求体。
- **技术方案**：
  - 在 `AppState` 新增 `pending_plex_pins: Arc<RwLock<HashMap<u64, PendingPlexPin>>>`（字段：`client_id`、`auth_token: Option<String>`、`created_at: Instant`，TTL 15 分钟，上限 64 条）。
  - `POST /api/v1/servers/plex/pin` 创建 PIN 后写入缓存；`GET /api/v1/servers/plex/pin/{pin_id}` 轮询到 `auth_token` 后仅存入后端缓存，对外响应改为 `{ id, code, auth_url, client_id, authorized: bool }`（**永不下发 `auth_token`**）；
  - `POST /api/v1/servers` 增加可选字段 `plex_pin_id: Option<u64>`，当传入时后端从缓存原子取出并移除（一次性消费）对应 `auth_token` 与 `client_id` 完成注册。
  - 同时保留手工粘贴 `access_token` 的兼容入口，避免影响已有高级用户工作流。

### 2.4 `config/default.toml` 收敛与转码 `Queued` 枚举精简（`OQ-002`, `OQ-004`）

- **`OQ-002`（选 B）**：删除未解析的 `config/default.toml` 及 `docker/app.Dockerfile:46` 的 `COPY config/default.toml`，在 `.env.example` 与 `docs/architecture/docker-deployment.md` 中明确 100% 环境变量单一真相源（无需引入 `toml` crate）。
- **`OQ-004`（选 A）**：从 `smp-core::TranscodeStatus` 移除未使用的 `Queued` 变体（同步更新 `docs/api/openapi.yaml`、`apps/web/src/types.ts`、`AGENTS.md` 状态说明），明确超并发快速返回 `409 Conflict` 并附清晰提示。

### 2.5 转码 `decode_mode` 可观测性与 HDR 策略（`OQ-003`, `OQ-008`）

1. **`DecodeMode` 枚举（`OQ-008`）**
   - 在 `smp-core` 定义 `DecodeMode`（`#[serde(rename_all = "snake_case")]`）：`RemuxCopy`、`FullHw`、`HybridCpuDecode`、`Software`。
   - `TranscodeJob` 新增 `#[serde(default)] pub decode_mode: DecodeMode`（兼容历史 SQLite JSON/行记录反序列化）。
   - `TranscodeManager::run_job_with_fallback` 在每次尝试（全 VAAPI → 混合 VAAPI → 软编）前准确更新 `j.decode_mode`，使 UI 设置页和 API 一目了然。
2. **HDR 透传默认 + 显式设置开关（`OQ-003`）**
   - **硬件现实**：目标主机为 Intel Celeron N5095A（4 核 15W，Debian 13 开源 `intel-media-va-driver` 未装闭源 OpenCL/Vulkan 色调映射插件）；4K 10-bit HDR 软件 `zscale` + `tonemap=hable` 在 N5095A 上预计仅 5–12 fps，无法满足 24/60fps 实时播放（**`Unverified`**，未实测但基于 CPU 算力估算）。
   - 因此按已批准的 `OQ-003=A`：`AppSettings` 增加可选布尔项 `#[serde(default)] pub force_hdr_tonemap: bool`（默认 `false`）；默认情况下 `decide_playback` 保留 HDR 透传（Win11 Edge/Chrome 与 DWM 自动处理 HDR/SDR 映射），仅当用户显式开启时触发 `DecisionReason::HdrRequiresToneMappingOrTranscode` 转码，并诚实告知 CPU 开销。

### 2.6 前端测试、健壮性与 MSE 能力探测（`OQ-009` / `REQ-OPS-003`, `REQ-OPS-006`）

1. **Vitest 选型**：与现有 `Vite 6.3.2` + `TypeScript 5.8.3` + `React 19.1.0` 原生同构，无需额外 Babel/Webpack 配置；搭配 `happy-dom`（轻量纯 JS DOM 实现，启动快于 `jsdom`）即可覆盖 `lib/vtt.ts`、`lib/capabilities.ts`、`lib/api.ts`、`lib/theme.ts` 核心单元测试。务必通过 `CI=true npx vitest run`（或在 `package.json` 的 `"test": "vitest run"`）避免交互式 watch 挂起。**`Unverified`**：需在 Phase 8 本地与容器内实测 `vitest` 与 `bun` / `node` 兼容性。
2. **React `ErrorBoundary`**：React 19 类组件 `componentDidCatch` + `getDerivedStateFromError` 包裹 `VideoPlayer`、`FileManagerPanel`、`StudioPanel` 与主路由，提供一键恢复/返回按钮，防止单模块异常白屏。
3. **`AbortController` 请求取消守卫**：在 `api.ts` 为 `listMedia` / `listLibraries` / `listFiles` 透传可选 `signal?: AbortSignal`，在 `App.tsx` 每次切换目录/搜索词时 `abort()` 上一次未完成请求，彻底消除慢源响应乱序覆盖新视图的竞态。
4. **`MediaSource.isTypeSupported` 校验**：在 `capabilities.ts` 保留 `MediaCapabilities.decodingInfo` + `canPlayType` 用于 DirectPlay 判定，同时对 `hevc`/`av1`/`vp9` 补充 `MediaSource.isTypeSupported(mseMime)`（仅在浏览器支持 MSE 时），确保 fMP4 Remux 判定更贴近 Shaka Player 真实解复用能力。

### 2.7 CI 门禁与工具链锁定（`OQ-010` / `REQ-OPS-004`, `REQ-OPS-005`）

- 新增 `rust-toolchain.toml` 锁定 `channel = "1.90.0"`、`components = ["rustfmt", "clippy"]`，与 `docker/app.Dockerfile` 和 `docker/transcoder.Dockerfile` 完全一致。
- 新增 `.github/workflows/ci.yml`：
  - `rust-check` Job：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets`（采用 `Swatinem/rust-cache@v2`）；
  - `web-check` Job：`bun install --frozen-lockfile`（或 `npm ci`）、`npm run lint`、`CI=true npm test`、`npm run build`。
- 后端集成测试在 `crates/server/tests/integration_playback.rs` 扩展 mock transcoder 场景：覆盖 Remux、Transcode、取消归属校验（400/403/200）、CORS 预检与 SSRF 拦截。

---

## 3. 第三方依赖与许可证审计（遵循 `AGENTS.md §19`）

### 3.1 既有生产运行时依赖基线
- **Rust 核心**：全部为 `MIT` / `Apache-2.0` / `ISC` / `BSD-3-Clause` / `Public Domain`（SQLite），零 AGPL/专有组件。
- **前端生产**：`react` (MIT)、`react-dom` (MIT)、`shaka-player` (Apache-2.0)、`lucide-react` (ISC)、`clsx` (MIT)、`tailwind-merge` (MIT)。
- **容器系统包**：Debian `bookworm-slim` 官方 `main` 仓库 `ffmpeg`（GPLv2+/LGPLv2.1+，**未启用 `--enable-nonfree`**）、`smbclient`（GPLv3+）、`intel-media-va-driver`（MIT/BSD-3-Clause）、`mesa-va-drivers`（MIT）。**注意**：若未来向外分发预构建 Docker 镜像，须随镜像附带 FFmpeg/Samba GPL 源码获取声明，当前仅自托管源码构建符合许可要求。

### 3.2 Phase 2 调研涉及的新增依赖评估（全部仅限 `devDependencies`）

| 拟引入依赖 | 作用范围 | 许可证 | 是否含 `isSemVerMajor` 升级 | 风险评估 |
| :--- | :--- | :---: | :---: | :--- |
| `vitest` (`^3.x`) | `apps/web` `devDependencies` | **MIT** | 否（新增） | 不进入生产前端 bundle，与 Vite 6 兼容（版本匹配待 Phase 8 实装验证 **`Unverified`**） |
| `happy-dom` (`^17.x`) | `apps/web` `devDependencies` | **MIT** | 否（新增） | 仅测试运行期使用，无原生二进制编译负担 |
| 后端 Rust 依赖 | **零新增 crate** | — | 否 | 按 IP 限流、DNS 解析器、原子 `0600`、指纹与 `DecodeMode` 全部基于现有 `tokio` / `reqwest` / `sha2` / `sqlx` 实现 |

---

## 4. `Unverified` 事项显式清单

以下技术假设在 Phase 2 尚未实机/本地执行，必须在 Phase 8–9 逐一验证：
1. **`Unverified`**：`SafeDnsResolver` 在 `reqwest 0.12` 中与 `rustls-tls`、IPv4/IPv6 双栈及本地 `127.0.0.1` Mock 集成测试的兼容性。
2. **`Unverified`**：`vitest` + `happy-dom` 在本机 Node 与 Docker `oven/bun:1.4.4-debian` 环境下的安装与 `CI=true` 执行耗时。
3. **`Unverified`**：Intel Celeron N5095A 在开源 `intel-media-va-driver` 下开启软件 HDR→SDR 色调映射时的实际帧率与 CPU 占用。
4. **`Unverified`**：真实 PGS 图形字幕、WebM（VP9+Opus）与 AV1 样本在远端容器的端到端实测表现（沿用 `docs/compatibility/playback-matrix.md` 待实测标注）。
