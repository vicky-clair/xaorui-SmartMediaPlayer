# SmartMediaPlayer — EGM Phase 4 独立 Goldfish 架构审查报告

- **治理阶段**：Phase 4 — Independent Goldfish Architecture Review（严格只读，零源码/既有文档修改）
- **审查基准**：Git `main@a572e7d` + Phase 0–3 治理文档（`docs/SITEMAP.md`、`docs/requirements/*`、`docs/research/*`、`docs/adr/0005`–`0007`、`docs/architecture/*`、`docs/api/openapi.yaml`、`docker-compose.yml`、`.env.example`）及全仓 Rust/TypeScript/Docker 源码
- **审查日期**：2026-12-15
- **独立审查者编队（4 名全新上下文隔离只读子代理）**：
  1. `egm-design`（Hostile Design Critic — 架构、安全边界、并发与资源经济学）：3 Critical / 5 High / 2 Medium / 0 Low（`DES-01`–`DES-10`）
  2. `egm-codebase-details`（Pedantic Codebase Details Auditor — 文档与源码逐行核验）：4 Critical / 5 High / 4 Medium / 2 Low（`CODE-01`–`CODE-15`）
  3. `egm-implementation-readiness`（Pragmatic Tech Lead — Phase 6/8 实施无歧义性）：2 Critical / 5 High / 3 Medium / 2 Low（`IMPL-01`–`IMPL-12`）
  4. `egm-zoom-out`（Skeptical Zoom-Out Architect — 极简、YAGNI 与家庭局域网投入产出比）：1 Critical / 2 High / 4 Medium / 2 Low（`ZOOM-01`–`ZOOM-09`）

---

## 1. 总体结论（Executive Summary）

4 名隔离上下文审查者合计产出 **46 条原始发现**，经交叉去重与根因归并后形成 **19 条规范审查项**（`GFR-001`–`GFR-019`）：

| 严重级别 | 去重后数量 | 审查项编号 | 分类分布 |
| :--- | :---: | :--- | :--- |
| **Critical** | **8** | `GFR-001` – `GFR-008` | 3 项既有基线高危安全缺陷 + 5 项 `ADR-0006`/`ADR-0007` 核心契约/实施阻塞 |
| **High** | **5** | `GFR-009` – `GFR-013` | 2 项既有基线进程/XSS/脱敏缺陷 + 3 项 `ADR-0006` 设计与边界缺口 |
| **Medium** | **4** | `GFR-014` – `GFR-017` | 2 项前端工具链/MSE 探测缺口 + 1 项内存/锁/阻塞 I/O + 1 项文档漂移 |
| **Low** | **2** | `GFR-018` – `GFR-019` | 前端竞态细节 + SITEMAP/OpenAPI/`.env.example` 同步缺口 |

**核心判定**：**禁止直接进入 Phase 6/8 实施，必须在 Phase 5（`docs/audits/review-resolution.md`）先完成分歧收敛与设计修订**。原因如下：

1. **发现 3 类此前审计未暴露的既有代码基线 Critical 安全缺陷**：
   - `GFR-002`：外挂字幕转 VTT（`routes.rs:1869-1877`）仍把上游凭据明文送进 FFmpeg `-headers` `argv`，同时 `smart-media-transcoder` 仍挂载 `smp-lan`；
   - `GFR-003`：开启 `SMP_ADMIN_TOKEN` 后 `/files/stream` 仍免鉴权（任意文件下载），而 Web SPA 未带令牌会全站 401 锁死；
   - `GFR-004`：`FileManager` 存在符号链接沙箱逃逸（`search_dir`）及通过指向根目录的软链绕过保护删空整个 `/app/media` 的灾难性缺陷（`delete_entry`/`rename`/`move_entry`）。
2. **`ADR-0006` / `ADR-0007` 存在多处 3–4 名审查者独立交叉印证的致命实施阻塞**：
   - `GFR-001`（**4/4 命中**）：`force_hdr_tonemap` 背后没有任何 FFmpeg 色调映射滤镜，开启后会输出发灰发白的劣化画面；
   - `GFR-005`（**4/4 命中**）：`main.rs:67` 缺少 `into_make_service_with_connect_info`，生产按 IP 限流将静默失效且 `X-Forwarded-For` 首跳可伪造；
   - `GFR-006`（**3/4 命中**）：`TranscoderClient` 把 `403`/`409` 全吞成 `502`，直接打爆 `ADR-0007` 规划的集成测试与并发契约；
   - `GFR-007`（**4/4 命中**）：`transcode_jobs` 是列式 SQL 表（`#[serde(default)]` 无效）且无读查询，`VideoPlayer.tsx` 也拿不到 `decode_mode`/`fallback_used`；
   - `GFR-008`（**4/4 命中**）：`.env.example:5` 的 `replace-with-strong-random-token` 绕过拒启黑名单，且 `docker-compose.yml` 漏透传新环境变量。
3. **存在 8 组需要 Phase 5 明确拍板的架构权衡点**（见第 4 节）：`egm-zoom-out` 指出部分 `ADR-0006`/`ADR-0007` 提案面向 1–2 人家庭局域网 N5095A 主机存在过度设计（如 `force_hdr_tonemap`、`app_meta` 表、重型 `SafeDnsResolver`、4 级按 IP 限流、Plex PIN 托管），与 `egm-design`/`egm-implementation-readiness` 的细化加固视角形成清晰对立，适合在 Phase 5 一次性收敛。

---

## 2. 详细审查发现（按严重级别排序）

### 2.1 Critical（8 项）

---

#### `GFR-001` [Critical] — `force_hdr_tonemap` 为无实际色调映射滤镜的"空开关"，且 N5095A 无法实时软色调映射
- **归并来源**：`ZOOM-01` (Critical)、`IMPL-01` (Critical)、`DES-07` (High)、`CODE-09` (High) — **4/4 独立命中**
- **精确位置**：
  - 文档：`docs/adr/0007-observability-hdr-policy-and-quality-gates.md:18-20`、`docs/requirements/feature-list.md:35`、`docs/research/technology-research.md:68-70`、`docs/research/technical-risks.md:14`、`docs/architecture/playback-pipeline.md:60`
  - 源码：`crates/core/src/models.rs:438-451,495-520`、`crates/playback/src/lib.rs:174-468`、`crates/transcoder/src/ffmpeg_args.rs:101-110,233-385`、`docker/transcoder.Dockerfile:29-37`、`apps/web/src/types.ts:225-234`、`apps/web/src/components/SettingsPanel.tsx`
- **根因分析**：
  1. `ADR-0007 §2` 新增 `AppSettings.force_hdr_tonemap: bool` 并使 `decide_playback` 返回 `DecisionReason::HdrRequiresToneMappingOrTranscode` + `PlaybackMethod::Transcode`，但 `TranscodeTargetConfig`、`StartJobRequest` 与 `build_hls_ffmpeg_args` 均**不含**任何 `tonemap_hdr` 字段或 FFmpeg HDR→SDR 色调映射滤镜（`zscale`+`tonemap` / `tonemap_vaapi` / `tonemap_opencl` / `libplacebo`）。
  2. 未说明与 `req.force_method`（如强制 Remux）及其他强制转码原因叠加时的优先级，也遗漏了 `types.ts`、`SettingsPanel.tsx` 和三语 `i18n.ts` 的 UI 同步清单；且 `REQ-F-015` 包含的帧率策略被静默略过。
  3. Debian Bookworm `intel-media-va-driver` 不含 OpenCL/Vulkan GPU 色调映射，而 15W Intel Celeron N5095A CPU 无法实时运行 4K 10-bit 软件色调映射。
- **真实影响**：
  - 用户开启 `force_hdr_tonemap` 后，FFmpeg 仅将 10-bit PQ/BT.2020 直接截断转换到 8-bit `nv12` `h264_vaapi`，产出**严重发灰、偏色的劣化 SDR 画面**（比 Windows 11 DWM + Edge/Chrome 原生直通 GPU 色调映射更差），同时白白消耗主机算力。
- **修改建议（Phase 5 二选一拍板）**：
  - **方案 A（极简推荐，`egm-zoom-out`）**：直接从 `ADR-0007` 裁剪 `force_hdr_tonemap` 开关，并清理未使用的 `DecisionReason::HdrRequiresToneMappingOrTranscode` 死枚举；在 `playback-pipeline.md` 明确记录"HDR 默认走 Direct Play / fMP4 Remux 直通，由客户端浏览器/OS GPU 负责色调映射"的架构决策，待未来有硬件色调映射能力时再单开 ADR。
  - **方案 B（完整端到端，`egm-implementation-readiness` / `egm-design`）**：在 `PlaybackDecision` 与 `TranscodeTargetConfig` 增加 `#[serde(default)] pub tonemap_hdr: bool`；实测确认 Bookworm `ffmpeg` 含 `libzimg`/`zscale` 后，在 `ffmpeg_args.rs` 强制走混合 VAAPI/软解路线并注入 `zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv` + `-color_primaries bt709 -color_trc bt709 -colorspace bt709`（排在 `scale`/`subtitles`/`hwupload` 之前），并在 UI 明确标注 4K 性能警告。

---

#### `GFR-002` [Critical] — `serve_session_subtitle` 仍将上游凭据明文传入 FFmpeg `argv`、绕过 `SafeDnsResolver`，且 `smart-media-transcoder` 仍挂在 `smp-lan`
- **归并来源**：`DES-01` (Critical)、`CODE-03` (Critical)、`CODE-13` (Medium) — **2 名审查者交叉证实**
- **精确位置**：
  - 源码：`crates/server/src/routes.rs:1851-1887`、`crates/transcoder/src/ffmpeg_args.rs:478-492`、`crates/transcoder/src/manager.rs:194,778-824`、`crates/samba/src/lib.rs:157-215`、`docker-compose.yml:70-72`
  - 文档：`docs/SITEMAP.md:101`、`docs/architecture/media-server-adapters.md:46,54`、`docs/architecture/docker-deployment.md:21`、`docs/adr/0005-lan-security-and-cors-policy.md:21-23`、`docs/api/openapi.yaml:333-340`
- **根因分析**：
  1. `ADR-0005`、`SITEMAP.md:101`、`media-server-adapters.md:54` 均宣称"所有转码与字幕提取统一经 `/api/v1/internal/sessions/{id}/raw` + `X-Bridge-Token` 代理，上游凭据不再进入 FFmpeg `argv`"。但实际 `serve_session_subtitle` (`routes.rs:1869-1878`) 在已通过 `state.stream_http` 拉取完外挂字幕内容后，若内容不是 `WEBVTT`，仍把原始 `sub_res.url` 和 `sub_res.headers`（含 `X-Plex-Token`、WebDAV `Authorization: Basic`、`X-Emby-Token`）直接发给 `transcoder.extract_subtitle_vtt`，最终被 `build_subtitle_vtt_args` (`ffmpeg_args.rs:487-488`) 拼进 FFmpeg `-headers` 命令行参数；且 `manager.rs:814-818` 报错时未调用 `redact_text_secrets`。
  2. `docker-compose.yml:70-72` 将 `smart-media-transcoder` 同时接入 `smp-internal` 和 **`smp-lan`**，与 `docker-deployment.md:21`（"仅走内部网络"）矛盾。由于 FFmpeg 和 `smbclient` 各自直接走 OS libc DNS 并跟随重定向，完全绕过 `ADR-0006` 仅挂在 `reqwest` 上的 `SafeDnsResolver`。
  3. `docs/api/openapi.yaml:333-340` 仍将该内部桥接接口记录为仅 Samba 使用且仅列 `X-Internal-Token`（未写 `X-Bridge-Token`）；`media-server-adapters.md:46` 与第 54 行自相矛盾。
- **真实影响**：
  - 加载 Plex/WebDAV 外挂 `.srt`/`.ass` 字幕时，长期凭据仍明文暴露在 `smart-media-transcoder` 容器的 `/proc/<pid>/cmdline` 和未脱敏错误日志中。
  - 若字幕 URL 发生恶意重定向或 DNS 重绑定，FFmpeg 可经 `smp-lan` 直接访问局域网或云元数据端点，彻底绕过 `smp-server` 的 SSRF 防护。
- **修改建议**：
  1. 修改 `routes.rs:1855-1887`：既然 `smp-server` 已将字幕内容读入内存，直接将原文写入共享目录 `state.transcode_dir/subtitles/src-<uuid>.<ext>`（或通过本地转换/内部桥接 URL），让 `transcoder.extract_subtitle_vtt` 只读取本地安全路径，严禁透传上游 `sub_res.url` 和 `sub_res.headers`；`manager.rs:814-818` 对 stderr 调用 `redact_text_secrets`。
  2. 在 `TranscodeManager::start_job` / `extract_subtitle_vtt` 限制输入源仅允许来自 `SMP_SELF_URL` 内部桥接源或 `transcode_dir/subtitles/` 内受控文件，随后从 `docker-compose.yml:70-72` 移除 `smart-media-transcoder` 的 `- smp-lan` 挂载，实现真正物理隔离。
  3. 同步更新 `openapi.yaml:333-340` 和 `media-server-adapters.md:46`。

---

#### `GFR-003` [Critical] — `SMP_ADMIN_TOKEN` 鉴权架构存在双向破洞：`/files/stream` 任意文件免鉴权下载 + Web UI 开启后全站 401 锁死
- **归并来源**：`DES-02` (Critical)
- **精确位置**：
  - 源码：`crates/server/src/routes.rs:168-205` (`optional_admin_auth`)、`crates/server/src/routes.rs:861-924` (`files_stream_entry`)、`apps/web/src/lib/api.ts:27-34,298-325`
  - 文档：`docs/adr/0005-lan-security-and-cors-policy.md:18-20,29`、`docs/architecture/docker-deployment.md:45`
- **根因分析**：
  1. 当配置 `SMP_ADMIN_TOKEN` 时，`optional_admin_auth` (`routes.rs:173-185`) 无条件放行 `GET` 匹配的 `/files/stream`、`/media/.../image`、`/extensions/fframes/clips/`、`/extensions/fframes/assets/`。与使用不可预测 UUIDv4 的 `/playback/sessions/{uuid}/...` 不同，`/files/stream?root_id=media&path=<可猜测路径>` 的 `root_id` 默认就是 `"media"`，意味着任意未认证访问者可直接下载挂载媒体目录下的所有文件与渲染成品。
  2. 与此同时，`apps/web/src/lib/api.ts:27-34` 从未发送 `X-Admin-Token` 或 `Authorization: Bearer`，前端也无任何登录/输入令牌界面。一旦运维人员按 `ADR-0005` 启用 `SMP_ADMIN_TOKEN`，Web SPA 对 `/servers`、`/libraries`、`/media`、`/settings`、`/files/list` 的所有请求会立即 401 瘫痪。
- **真实影响**：
  - `SMP_ADMIN_TOKEN` 在真实部署中**不可用**（开了前端直接打不开），且即便绕过前端用 API 调用，核心媒体文件与图片接口仍处于裸奔状态。
- **修改建议**：
  1. 若保留 `SMP_ADMIN_TOKEN` 能力（需在 Phase 5 明确是否纳入当前里程碑或修订 `ADR-0005`）：引入 `POST /api/v1/auth/login` 校验 `SMP_ADMIN_TOKEN` 后签发 `HttpOnly; SameSite=Strict` 会话 Cookie（同时兼容 `X-Admin-Token`/`Bearer` 供脚本调用），前端遇 401 弹出极简解锁框；随后撤除 `/files/stream`、`/media/.../image`、`/extensions/fframes/{clips,assets}/*` 的免鉴权豁免（`<video>`/`<img>` 自动携带同源 Cookie）。
  2. 若短期仅面向可信局域网（不实现前端登录流），则必须在 `ADR-0005` 与 `docker-deployment.md` 诚实标注 `SMP_ADMIN_TOKEN` 当前仅适用于 API/反代注入场景，并立即收紧 `/files/stream` 的免鉴权豁免（改用短时签名或会话令牌）。

---

#### `GFR-004` [Critical] — `FileManager` 符号链接沙箱逃逸（`search_dir`）与软链指向根目录导致 `/app/media` 整库误删
- **归并来源**：`DES-03` (Critical)
- **精确位置**：
  - 源码：`crates/server/src/file_manager.rs:232-246` (`resolve_existing`)、`281,389,440-442` (`list_dir`, `search_dir`)、`497-516,562-593,635-661` (`rename`, `move_entry`, `delete_entry`)
- **根因分析**：
  1. **递归搜索沙箱逃逸**：`search_dir` (`file_manager.rs:389,440-441`) 调用 `ent.metadata().await`（自动跟随符号链接）并把 `ent.path()` 推入 BFS 队列，全程未对子项调用 `canonicalize` 校验 `starts_with(&canon_root)`。只要 `/app/media` 内存在指向 `/etc`、`/app/config` 或 `/` 的符号链接，即可越狱枚举容器文件系统 5 层目录结构与文件大小。
  2. **删根保护绕过与穿透删目标**：`resolve_existing` (`file_manager.rs:237-245`) 返回 `(canon_target, 未规范化的 rel_str)`。`delete_entry` (`:641-659`) 存在两个致命叠加错误：
     - 对已经 `canonicalize` 的 `target_abs` 再调 `symlink_metadata`，永远看不到符号链接本身，导致删除一个软链时会直接**删除软链指向的真实目标文件/目录**；
     - 若媒体目录内存在指向根目录的软链（如 `/app/media/all -> /app/media`），`canon_target == "/app/media"`（通过 `starts_with(&canon_root)`），而 `target_rel == "all"`（非空，**绕过第 642 行 `if target_rel.is_empty()` 删根保护**！），随后第 652 行直接执行 `tokio::fs::remove_dir_all("/app/media")` **清空整个媒体根目录**！`rename` (`:500`) 和 `move_entry` (`:564`) 存在完全相同的 `rel.is_empty()` 缺陷。
- **真实影响**：
  - NAS 媒体目录中常见的整理软链（如 `All -> /app/media` 或 `Extras -> /mnt/disk2`）在前端文件管理器中一旦被误点删除，将直接摧毁整个媒体库或目标目录；攻击者/用户也可借助软链探测容器敏感目录。
- **修改建议**：
  1. 在 `list_dir` 与 `search_dir` 中优先使用 `tokio::fs::symlink_metadata`，默认跳过符号链接（或先 `canonicalize` 验证 `starts_with(&canon_root)` 并用 `(dev, ino)` 集合防止软链环）。
  2. 在 `delete_entry`、`rename`、`move_entry` 中改为先 `canonicalize` **父目录**并验证 `canon_parent.starts_with(&canon_root)`，再拼接经单层文件名校验的末段（**不跟随末尾软链**），对未跟随路径调 `symlink_metadata`，并显式强制 `target_abs != canon_root`（以及规范化后不等于 `canon_root`）；删除软链时仅 `remove_file` 解除链接本身。补齐软链逃逸与删根绕过回归单测。

---

#### `GFR-005` [Critical] — `ADR-0006 §1` 限流缺少 `into_make_service_with_connect_info` 致生产静默失效、`X-Forwarded-For` 首跳可伪造与播放拖动误杀风险
- **归并来源**：`CODE-01` (Critical)、`IMPL-04` (High)、`DES-04` (High)、`ZOOM-04` (Medium) — **4/4 独立命中**
- **精确位置**：
  - 文档：`docs/adr/0006-security-hardening-and-env-config.md:18-20`、`docs/research/technology-comparison.md:7-15`、`docs/research/technology-research.md:20-25`、`docs/requirements/feature-list.md:31`
  - 源码：`crates/server/src/main.rs:67`、`crates/server/src/state.rs:38-69,147`、`crates/server/src/routes.rs:45-116,270-279,348-357`、`crates/core/src/error.rs:11-75`
- **根因分析**：
  1. **生产静默失效**：`crates/server/src/main.rs:67` 调用的是 `axum::serve(listener, router).await?` 而非 `router.into_make_service_with_connect_info::<SocketAddr>()`。在 Axum `0.8.9` 中，未启用 `with_connect_info` 时 `Option<ConnectInfo<SocketAddr>>` 永远为 `None`，所有生产流量都会静默落入 `127.0.0.1` 单桶，而 `oneshot` 单元测试却全部通过。
  2. **`X-Forwarded-For` 伪造与溢出策略未定义**：`ADR-0006` 规定取 `X-Forwarded-For` **首跳（最左）**，而标准反代将真实客户端 IP 追加在**最右**，客户端任意伪造请求头即可绕过限流并打满 1,024 桶上限（且满桶后淘汰 vs 拒绝策略未定义）。
  3. **契约与路由映射不全**：未规定 HTTP `429 Too Many Requests` + `Retry-After` 响应头，未覆盖 `POST /servers/plex/pin`、`GET /servers/plex/pin/{pin_id}`、`POST /extensions/fframes/render`、`PATCH/DELETE /media/{server_id}/{external_id}`，也未说明 Docker Bridge NAT 下所有局域网设备可能共享网桥网关 IP。
  4. **单用户误杀风险（`ZOOM-04`）**：对 `POST /playback/sessions` 设 `30/60s` 会在单用户快速拖动 HLS、切音轨/字幕或连看选集时触发 429，而转码过载已有 `SMP_MAX_CONCURRENT_JOBS=2` 原子硬限制。
- **修改建议（Phase 5 权衡拍板）**：
  - **方案 A（修正后的分级按 IP 限流，`CODE-01`/`IMPL-04`/`DES-04`）**：`main.rs:67` 改用 `into_make_service_with_connect_info::<SocketAddr>()` 并补真实 `TcpListener` 集成测试；`SMP_TRUST_PROXY=true` 时取 `X-Forwarded-For` **最右**有效 IP（或 `X-Real-IP`）；返回 `429` + `Retry-After`；满 1,024 桶先清理过期项再 LRU 淘汰最旧桶；明确完整路由-桶映射表，并取消或大幅放宽 `POST /playback/sessions` 阈值。
  - **方案 B（家庭局域网极简方案，`ZOOM-04`）**：不引入 1,024 桶与 `SMP_TRUST_PROXY`，复用现有 `RateLimiter` 维护 2 个全局限流桶（`auth` 20/60s 与 `heavy_op` 10/60s 覆盖 render/删除），不对 `POST /playback/sessions` 限流。

---

#### `GFR-006` [Critical] — `TranscoderClient` 将 `400`/`403`/`404`/`409` 全部吞并成 `502 Bad Gateway`，直接破坏 `ADR-0007` 契约与集成测试
- **归并来源**：`CODE-02` (Critical)、`IMPL-07` (High)、`DES-09` (Medium) — **3/4 独立命中**
- **精确位置**：
  - 源码：`crates/server/src/transcoder_client.rs:93-99,149-174`、`crates/core/src/error.rs:61-74`、`crates/transcoder/src/manager.rs:284,663`、`crates/server/src/routes.rs:1247,2071-2089`
  - 文档：`docs/adr/0007-observability-hdr-policy-and-quality-gates.md:10,22,32`、`docs/api/openapi.yaml:364-381`
- **根因分析**：
  - `smp-transcoder` 已正确返回 `409 Conflict`（超过并发上限）和 `403 Forbidden`（`session_id` 不匹配取消任务），但 `TranscoderClient::{start_job, cancel_job, extract_subtitle_vtt, render_studio_clip}` 将所有非 2xx 响应统统包装为 `AppError::Transcoder(...)`，被 `crates/core/src/error.rs:70` 统一映射为 HTTP **`502 Bad Gateway`**。
- **真实影响**：
  - 并发超限时前端拿到 `502` 而非 `409 Conflict`，直接使 `ADR-0007` 删除 `TranscodeStatus::Queued` 的核心前提落空；
  - `ADR-0007 §5` 规划的 Mock Transcoder 集成测试（断言取消归属返回 `400/403/200`）必然在 `403` 用例上失败。
- **修改建议**：
  - 在 `crates/server/src/transcoder_client.rs` 提取统一的错误响应状态映射辅助函数：解析上游 JSON `ErrorResponse.message`（回退原文本），精确透传 `400 -> AppError::BadRequest`、`403 -> AppError::Forbidden`、`404 -> AppError::NotFound`、`409 -> AppError::Conflict`，仅传输层故障或 `5xx` 映射为 `AppError::Transcoder` (`502`)。将该项正式写入 `ADR-0007` 变更范围。

---

#### `GFR-007` [Critical] — `decode_mode` SQLite 持久化误判、`transcode_jobs` 只写无读、迁移命名冲突及播放器 HUD 缺失数据源
- **归并来源**：`IMPL-02` (Critical)、`CODE-06` (High)、`CODE-07` (High)、`ZOOM-06` (Medium)、`DES-10` (Medium) — **4/4 独立命中**
- **精确位置**：
  - 文档：`docs/adr/0007-observability-hdr-policy-and-quality-gates.md:15-17,21-22`、`docs/adr/0006-security-hardening-and-env-config.md:26`、`docs/research/technology-research.md:44,64-67`、`docs/architecture/hardware-acceleration.md:32,38`、`AGENTS.md:309-317`、`docs/api/openapi.yaml:582`
  - 源码：`crates/storage/migrations/0001_initial.sql:24-39`、`crates/storage/src/lib.rs:216-264`、`crates/core/src/models.rs:374-470`、`crates/transcoder/src/manager.rs:277,675,757`、`crates/server/src/routes.rs:1228-1237,1333-1352`、`apps/web/src/components/VideoPlayer.tsx:1375-1422`、`apps/web/src/lib/api.ts`
- **根因分析**：
  1. **列式表误判**：`ADR-0007:16` 声称 `#[serde(default)]` 确保旧 SQLite 数据兼容，但 `transcode_jobs` (`0001_initial.sql:24-39`) 是关系列式表（无 `decode_mode` 列，仅 `target_json` 为 JSON）。`#[serde(default)]` 只保护 HTTP JSON 反序列化，对 SQLite 持久化无效。
  2. **只写无读与残留 `"queued"`**：`ADR-0007:22` 要求 `smp-storage` 读库映射兼容历史未知状态，但 `crates/storage/src/lib.rs` 根本**没有任何读取 `transcode_jobs` 的函数**（只写不读且无限增长），且第 222 行仍硬编码 `.unwrap_or_else(|| "queued".to_string())`。移除 `TranscodeStatus::Queued` 偏离 `AGENTS.md §11`，但 `ADR-0007` 未声明 `Supersedes / Amends: AGENTS.md §11`。
  3. **迁移命名冲突与 `Default` 缺失**：`ADR-0006:26` 用 `0004_app_meta.sql`，`technology-research.md:44` 用 `0004_app_meta_key_fingerprint.sql`；`DecodeMode` 未指定 `#[default]` 变体及 QSV/NVENC 映射规则。
  4. **播放器 HUD 数据断层**：`ADR-0007:17` 要求在播放诊断面板展示 `decode_mode`，`hardware-acceleration.md:32` 甚至已经错写为当前已展示 `fallback_used`，但 `VideoPlayer.tsx:1375-1422` 只消费 `PlaybackSession`，从不请求 `/api/v1/transcodes`，`api.ts` 连 `getPlaybackSession` 都未封装，且 `PlaybackSession`/`PlaybackDecision` 既无 `decode_mode` 也无 `fallback_used`。
- **修改建议（Phase 5 权衡拍板）**：
  - **方案 A（完整实现，`IMPL-02`/`CODE-06`/`CODE-07`）**：统一迁移命名（如 `0004_app_meta.sql` + `0005_transcode_decode_mode.sql` 或合并，并顺手 `UPDATE transcode_jobs SET status='expired' WHERE status='queued'` + 清理历史超额行）；`DecodeMode` 设 `#[default] Software`；修复 `storage/src/lib.rs:222` 为 `"preparing"`；在 `PlaybackSession` 增加 `decode_mode` 与 `fallback_used` 并在 `get_playback_session` 实时同步；前端 HUD 打开时刷新一次会话；`ADR-0007` 补 `Amends: AGENTS.md §11`；修正 `hardware-acceleration.md:32`。
  - **方案 B（轻量化，`ZOOM-06`）**：`decode_mode` 仅保留在内存态 `TranscodeJob` + `tracing::info!` 结构化日志（不扩 SQLite 列、不改 3 语言 UI），但仍必须修复 `storage/src/lib.rs:222` 的 `"queued"`、清理 `manager.rs` 3 处 `Queued` 分支、补 `Amends: AGENTS.md §11` 与修正 `hardware-acceleration.md:32`。

---

#### `GFR-008` [Critical] — `SMP_INTERNAL_TOKEN` 拒启黑名单漏掉 `.env.example` 实际占位值、`docker-compose.yml` 漏透传环境变量且 `state.rs` 重复解析
- **归并来源**：`CODE-04` (Critical)、`IMPL-03` (High)、`DES-05` (High)、`ZOOM-07` (Medium)、`IMPL-12` (Low) — **4/4 独立命中**
- **精确位置**：
  - 源码：`.env.example:5`、`docker-compose.yml:11-26,53-61`、`crates/server/src/main.rs:32-35`、`crates/server/src/state.rs:116-117`、`crates/transcoder/src/main.rs:22-25`、`crates/server/src/routes.rs:2527,2567,2650,2673`、`crates/server/tests/integration_playback.rs:128`
  - 文档：`docs/adr/0006-security-hardening-and-env-config.md:23-24,30,36`、`docs/research/technical-risks.md:8,10`
- **根因分析**：
  1. `.env.example:5` 提供的模板值是 `SMP_INTERNAL_TOKEN=replace-with-strong-random-token`（32 字符），而 `ADR-0006:24` 黑名单仅包含 `change-me-in-env-file` 和 `smp-dev-internal-token`。用户 `cp .env.example .env && docker compose up` 会直接绕过拒启校验，在生产运行 Git 公开占位令牌。
  2. `docker-compose.yml` 未透传 `SMP_ALLOW_DEV_TOKEN`、`SMP_TRUST_PROXY` 和 `SMP_SELF_URL` 到容器 `environment:`；即使用户按文档在 `.env` 配置了 `SMP_ALLOW_DEV_TOKEN=1`，容器内也读不到，导致持续崩溃重启。
  3. `crates/server/src/state.rs:116-117` 独立于 `main.rs:32-35` 再次读取 `SMP_INTERNAL_TOKEN`（默认 `"smp-dev-internal-token"`）。若把 fail-closed 校验塞进 `AppState`，会直接破坏 5 个现有 `cargo test` 单测。
- **修改建议（Phase 5 权衡拍板）**：
  - **方案 A（Fail-Closed 修正版，`CODE-04`/`IMPL-03`/`DES-05`）**：在 `smp-core::security` 新增 `validate_internal_token(raw, allow_dev)`，黑名单纳入 `replace-with-strong-random-token`（不区分大小写且 `.trim()`），仅在两个二进制的 `main.rs` 调用并将已校验 token 注入 `AppState`（移除 `state.rs:116-117` 重复读取，保持 `cargo test` 零 env 依赖）；在 `docker-compose.yml` 透传 `SMP_ALLOW_DEV_TOKEN`、`SMP_TRUST_PROXY`、`SMP_SELF_URL` 并移除 `:-change-me-in-env-file` 默认值。
  - **方案 B（零配置自动生成，`ZOOM-07`）**：借鉴 `load_or_create_master_key` 模式，未配置 `SMP_INTERNAL_TOKEN` 时在共享卷原子生成 `0600` 32 字节随机令牌（无需 `SMP_ALLOW_DEV_TOKEN` 逃生阀，保持 `docker compose up` 开箱即用），或在 `docker-compose.yml` 直接用 `${SMP_INTERNAL_TOKEN:?...}` 让 Compose 解析期立即报错。

---

### 2.2 High（5 项）

---

#### `GFR-009` [High] — 子进程孤儿化（缺 `.kill_on_drop(true)` 与超时）、重型任务无并发信号量与磁盘/缓存泄漏
- **归并来源**：`DES-06` (High)
- **精确位置**：
  - 源码：`crates/transcoder/src/manager.rs:778-824,828-1076,1086-1123,1169-1215`、`crates/server/src/fframes_ext.rs:165-246,339-384`、`crates/server/src/routes.rs:1050-1064,2154-2362`、`crates/server/src/transcoder_client.rs:250`、`crates/samba/src/lib.rs:209-224`
- **根因分析**：
  1. **必现孤儿进程（违反 `AGENTS.md §11`）**：`extract_subtitle_vtt` (`manager.rs:804`)、`run_ffmpeg_with_timeout` (`:1172`)、`probe_local_video` (`:1199`)、`run_smb_cmd_in_dir` (`samba/src/lib.rs:211`) 以及 `fframes_ext.rs:233,260,369`（甚至**完全没有超时**）均未设置 `.kill_on_drop(true)`；Future 超时或被丢弃时子进程继续在后台无限运行。
  2. **无并发信号量**：`max_concurrent_jobs` 仅限制 `start_job`，对高负载的 `render_studio_clip`、`extract_subtitle_vtt` 和 `fframes_ext` 完全无并发限制。
  3. **超时错配与上传目录泄漏**：`TranscoderClient::render_studio_clip` 客户端超时 **315s** (`transcoder_client.rs:250`)，而服务端最长可跑 VAAPI(300s)+软编回退(300s)+ffprobe(20s)+poster(25s) = **645s**，导致 `routes.rs:2357-2362` 在 315s 时提前删除 `_uploads/src-*.mp4` 截断正在读文件的 FFmpeg；若客户端上传中途断开，最多 200 MB 残片永久滞留 `fframes/_uploads/`。
  4. **文件/目录竞态与无界增长**：`extract_subtitle_vtt` 直接写 `{cache_key}.vtt` 无临时文件原子替换（并发写损坏缓存）；`fframes_ext::render_clip` 按秒级时间戳命名（同秒碰撞）；`cleanup_expired_jobs` (`manager.rs:1102-1121`) 未等 `done_rx` 就 `remove_dir_all`；`routes.rs:1054-1063` 淘汰空闲会话时未取消关联转码任务也未删除 `burn-{session_id}.vtt`；`cache/transcode/subtitles/` 无过期清理。
- **修改建议**：
  1. 对 `transcoder`/`samba`/`fframes_ext` 的所有 `tokio::process::Command` 统一加 `.kill_on_drop(true)` 和显式 `tokio::time::timeout`。
  2. 为 `render_studio_clip`/`fframes_render`（并发=1）和 `extract_subtitle_vtt`（并发=2）加 `Semaphore`；Studio 总预算收敛到 `< 315s`（如 280s）；`_uploads/` 用 RAII Drop Guard + 启动扫描清理；`fframes_ext` 改用 UUID 文件名。
  3. `extract_subtitle_vtt` 改为写同目录临时文件再原子 `rename`；`cleanup_expired_jobs` 等待 `done_rx`（带超时）；会话淘汰时异步取消关联转码并清理 `burn-*.vtt`；为 `subtitles/` 增加 TTL 定期清理。

---

#### `GFR-010` [High] — `proxy_media_image` 同源 XSS 与 OOM、`redact_text_secrets` 多头脱敏提前中断及生产回环/内部 SSRF 缺口
- **归并来源**：`DES-08` (High)
- **精确位置**：
  - 源码：`crates/server/src/routes.rs:931-979` (`proxy_media_image`)、`crates/core/src/security.rs:92-97,113-134,321-343`
- **根因分析**：
  1. **同源 XSS 与 OOM**：`proxy_media_image` (`routes.rs:961-978`) 原样透传上游 `Content-Type`、未设置 `X-Content-Type-Options: nosniff`，且用 `resp.bytes().await` 无上限缓冲。若上游返回 `image/svg+xml` 或 `text/html`，脚本将在 SmartMediaPlayer 同源下执行（绕过 CORS 直接调用所有 `/api/v1/*` 写删端点）；返回超大响应体可直接 OOM 杀掉服务。
  2. **多头脱敏逻辑 Bug**：`redact_text_secrets` (`security.rs:333-341`) 的 `while let Some(pos) = out.find(header_prefix)` 每次从索引 `0` 重搜，替换第 1 个头为 `REDACTED` 后，下一次迭代仍命中第 1 个位置并因 `== "REDACTED"` 直接 `break`，导致日志/stderr 中第 2 个及以后的同类认证头**完全不脱敏**；且大小写敏感，漏掉了 Jellyfin 的 `X-MediaBrowser-Token:` 和 `X-Admin-Token:`。
  3. **SSRF 边缘绕过**：`validate_server_url` (`security.rs:93`) 未去末尾点（如 `metadata.google.internal.`）；生产默认放行 `127.0.0.1`/`::1` 及 `smart-media-transcoder:8081` 允许局域网调用 `POST /servers/test` 发起自 SSRF。
- **修改建议**：
  1. `proxy_media_image` 强制 `Content-Type` 白名单（`image/jpeg`、`image/png`、`image/webp`、`image/gif`、`image/avif`，显式拒绝 `svg`/`html`）、分块限流上限（如 10 MB），并附加 `X-Content-Type-Options: nosniff` 与 `Content-Security-Policy: default-src 'none'; sandbox`。
  2. 修复 `redact_text_secrets` 使用递进游标 offset + 大小写不敏感匹配，补齐 `X-MediaBrowser-Token` 与 `X-Admin-Token` 并加多头单元测试。
  3. `validate_server_url` 剥离主机名末尾 `.`；生产默认禁止访问 `SMP_TRANSCODER_URL`/`SMP_SELF_URL` 与回环地址（`#[cfg(test)]` 或显式 `SMP_ALLOW_LOOPBACK_UPSTREAM=1` 除外）。

---

#### `GFR-011` [High] — `SafeDnsResolver` 编译与可见性缺陷、双栈/mDNS 局域网误杀风险与家庭场景投入产出比争议
- **归并来源**：`CODE-05` (High)、`IMPL-05` (High)、`ZOOM-03` (High)、`DES-08` (High) — **4/4 独立命中**
- **精确位置**：
  - 文档：`docs/adr/0006-security-hardening-and-env-config.md:21-22,38`、`docs/research/technology-comparison.md:19-26`、`docs/research/technology-research.md:26-31`、`docs/architecture/media-server-adapters.md:60`
  - 源码：`crates/core/src/security.rs:113`、`crates/core/src/lib.rs:10-13`、`crates/adapters/Cargo.toml:7-13`、`crates/adapters/src/lib.rs:459-479`、`crates/samba/src/lib.rs:107-115`
- **根因分析**：
  1. **直接编译报错缺口**：`is_blocked_metadata_ip` (`security.rs:113`) 是私有 `fn` 未在 `crates/core/src/lib.rs` 导出；`crates/adapters/Cargo.toml` 未引入 `tokio.workspace = true`；`reqwest::dns::Resolve::resolve` 收到的是无端口 `Name`，必须用 `lookup_host((name.as_str(), 0))` 并显式处理空结果与 IP 字面量直通。
  2. **双栈/mDNS 局域网误杀 vs 重绑定权衡**：`IMPL-05` 要求严格 **fail-all**（任意解析结果命中封禁 IP 即拒连）以防双记录 DNS 重绑定；但 `ZOOM-03` 指出家庭 IPv6/mDNS 路由器（如 `plex.local`）常同时返回 `192.168.x.x` 和 `fe80::` 链路本地地址，fail-all 会直接误杀合法局域网 NAS！
  3. **Samba 范围未界定**：`SambaAdapter` 直接调 `smbclient` 子进程，未经过 `reqwest`（若需覆盖须在 Rust 侧预解析并用 `-I <ip>` 固定目标 IP）。
- **修改建议（Phase 5 权衡拍板）**：
  - **方案 A（完整 `SafeDnsResolver` + 兼容双栈，`CODE-05`/`IMPL-05`）**：导出 `pub fn is_blocked_metadata_ip`，为 `crates/adapters` 添加 `tokio` 依赖；对云元数据网段（`169.254.169.254`、`100.100.100.200`、`fd00:ec2::/32`）坚持 fail-all，对局域网多记录中的 `fe80::` 过滤并优先使用有效 RFC1918/ULA/公网地址（仅当过滤后为空才拒绝）；明确 `SambaAdapter` 预解析或显式排除边界。
  - **方案 B（家庭局域网轻量化，`ZOOM-03`）**：将完整 `reqwest::dns::Resolve` 降级为云部署可选需求，当前仅在 `POST /servers` 与 `POST /servers/test` 入库前做一次 `lookup_host` 检查（并过滤 `fe80::`），零 `reqwest` 内部 trait 侵入。

---

#### `GFR-012` [High] — Plex PIN 后端托管遗漏 `POST /servers/test`（破坏 UI 测试连接）、缺少 `client_id`/密钥绑定导致令牌劫持风险
- **归并来源**：`CODE-08` (High)、`IMPL-06` (High)、`DES-04` (High)、`ZOOM-08` (Low) — **4/4 独立命中**
- **精确位置**：
  - 文档：`docs/adr/0006-security-hardening-and-env-config.md:20,27-28`、`docs/research/technology-research.md:48-55`、`docs/architecture/media-server-adapters.md:61`
  - 源码：`crates/plex/src/lib.rs:27-34,585-591`、`crates/server/src/routes.rs:233-244,266-442`、`apps/web/src/components/ServersPanel.tsx:47-143`、`apps/web/src/lib/api.ts:60-108`
- **根因分析**：
  1. **破坏现有 UI 流程**：`ServersPanel.tsx:47-77,130-143` 支持 Plex PIN 授权后先点"测试连接"（`POST /api/v1/servers/test`）再点"保存"（`POST /api/v1/servers`）。`ADR-0006:28` 仅让 `POST /servers` 支持 `plex_pin_id`，漏掉了共享 `CreateServerPayload` 的 `test_server`。
  2. **令牌外泄劫持风险（`DES-04`）**：`pin_id` 是 `plex.tv` 发放的顺序可预测 `u64`。若 `POST /servers` 仅凭 `plex_pin_id` 消费托管令牌而不校验 `client_id`（或随机 256-bit `escrow_secret`），局域网攻击者猜测 `pin_id` 并提交 `base_url: "http://attacker:9999"` 即可触发 `PlexAdapter::authenticate` 将受害者 `X-Plex-Token` 明文发给攻击者！
  3. **接口与边界遗漏**：`POST /servers/plex/pin` 仍返回带 `auth_token` 的原始 `PlexPinResponse` 且不在限流组内；未规定过期/未授权/已消费/`client_id` 不匹配对应的 HTTP 状态码（`404`/`400`/`403`）；若在 `authenticate()` 成功前就移除 PIN，URL 输错将导致授权作废。
- **修改建议（Phase 5 权衡拍板）**：
  - **方案 A（安全完整的 PIN 托管，`CODE-08`/`IMPL-06`/`DES-04`）**：`POST /servers/plex/pin` 与 `GET /servers/plex/pin/{pin_id}` 统一返回脱敏 `PlexPinStatusDto { id, code, auth_url, client_id, authorized }`；`pending_plex_pins` 强制同时绑定 `(pin_id, client_id)`（或随机 `escrow_secret`），限制最大尝试次数；`POST /servers/test` 支持非破坏性 peek `plex_pin_id`；`POST /servers` 仅在 `authenticate + upsert_server` 成功后 consume；明确 `404`/`400`/`403` 契约并纳入认证限流。
  - **方案 B（按当前需求延后，`ZOOM-08`）**：因当前仅用 Emby/Jellyfin/Samba（`open-questions.md:14`），延后 `REQ-SEC-006` 至 Plex 实际启用前再做，减少短期状态表与前端改动面。

---

#### `GFR-013` [High] — 主密钥指纹 `app_meta` 表必要性争议、派生密钥域分离、0 字节 `secret.key`/Windows 兼容与 Samba `TempAuthFile` 同类 `umask` 竞态
- **归并来源**：`ZOOM-02` (High)、`DES-04` (High)、`IMPL-08` (Medium)、`CODE-10` (Medium) — **4/4 独立命中**
- **精确位置**：
  - 文档：`docs/adr/0006-security-hardening-and-env-config.md:25-26,37`、`docs/research/technology-comparison.md:30-37`、`docs/research/technology-research.md:40-46`
  - 源码：`crates/core/src/security.rs:17-29,45-63`、`crates/storage/Cargo.toml:7-15`、`crates/storage/src/lib.rs:38-73,157-214`、`crates/server/src/main.rs:71-101`、`crates/samba/src/lib.rs:57-85`
- **根因分析**：
  1. **`app_meta` 冗余与空库误锁（`ZOOM-02`/`DES-04`）**：`SecretVault::decrypt` 使用 **AES-256-GCM**（128-bit 认证标签），启动时试解密 `media_servers` 中已有 1 条密文已经提供比截断 SHA-256 前缀更强的密钥一致性证明；而在 `media_servers` 为 0 行时，重新生成 `secret.key` 零数据损失，引入 `app_meta` 反而会导致空库误锁（且已有 `app_settings` KV 表）。
  2. **实现细节缺口（`IMPL-08`/`CODE-10`）**：`SecretVault` 目前构造完 `Aes256Gcm` 即丢弃派生密钥，且 `smp-storage` 不依赖 `sha2`/`hex`；若保留指纹，必须显式域分离 `hex(SHA-256(b"smp-vault-fp-v1:" || derived_key))[..16]` 避免泄漏密钥材料前缀；`main.rs:80-85` 对 0 字节 `config/secret.key` 会落入新建分支导致 `create_new(true)` 报 `AlreadyExists`，且 `.mode(0o600)` 必须加 `#[cfg(unix)]` 否则破坏 Windows `cargo test`。
  3. **遗漏同类 `umask` 竞态（`DES-04`/`CODE-10`）**：`crates/samba/src/lib.rs:75-83` (`TempAuthFile::create`) 在**每次 SMB 命令执行时**都先 `tokio::fs::write` 明文 SMB 密码到 `/tmp` 再 `set_permissions(0o600)`，风险频率远高于只创建一次的 `secret.key`，却被 `ADR-0006 §3` 遗漏。
- **修改建议**：
  1. **必做（无争议）**：`config/secret.key`（加 `#[cfg(unix)]` + 0 字节文件显式报错）与 `crates/samba/src/lib.rs:75-83` (`TempAuthFile::create`) 同步改为原子 `OpenOptions::create_new(true).mode(0o600)`。
  2. **Phase 5 二选一拍板**：
     - **方案 A（极简推荐，`ZOOM-02`）**：放弃 `0004_app_meta.sql` 和 `app_meta` 表，在 `Storage::connect` 内直接加 ~10 行 `verify_vault_key()`：若 `media_servers` 存在记录则对首条 `encrypted_token` 试解密，失败立即终止启动并给出恢复指引。
     - **方案 B（保留 `app_meta`，`IMPL-08`/`DES-04`）**：在 `SecretVault` 暴露域分离 `fingerprint(&self) -> &str`，并明确 `media_servers` 为 0 行时允许覆盖更新指纹避免空库误锁。

---

### 2.3 Medium（4 项）

---

#### `GFR-014` [Medium] — CI（Node 22 + `npm ci`）与 Docker（`oven/bun:1.4.4` 无 `bun.lock`）前端工具链分裂及 Vitest/`tsconfig` 缺口
- **归并来源**：`ZOOM-05` (Medium)、`IMPL-10` (Medium)、`CODE-15` (Low) — **3/4 独立命中**
- **精确位置**：
  - 文档：`docs/adr/0007-observability-hdr-policy-and-quality-gates.md:24,27,31`、`docs/research/technology-comparison.md:52-59,84-91`、`docs/architecture/docker-deployment.md:8`
  - 源码：`docker/app.Dockerfile:2-7`、`apps/web/package.json:1-29`、`apps/web/tsconfig.json:15-19`、`apps/web/package-lock.json`
- **根因分析**：
  - `ADR-0007` 在 CI 使用 `Node 22 + npm ci`（锁定 `package-lock.json`），而 `docker/app.Dockerfile:2-7` 使用 `oven/bun:1.4.4-debian` 执行 `bun install`（Bun 不消费 `package-lock.json` 且仓库无 `bun.lock`，每次构建动态拉取浮动 semver 版本），`TD-008` 表头与正文结论亦自相矛盾。
  - 开启 `noUnusedLocals`/`noUnusedParameters` 并引入 Vitest 后，未指定 `vitest.config.ts`、`happy-dom` 环境、显式 import 与 `tsc -b` 协同规则。
- **修改建议（Phase 5 统一拍板）**：
  - **方案 A（统一 Node 22 + `npm ci` + Vitest）**：`docker/app.Dockerfile` Stage 1 改用 `node:22-bookworm-slim` + `npm ci`，与 CI 100% 共享 `package-lock.json`；明确 `apps/web/vitest.config.ts` (`environment: 'happy-dom'`)、显式 `import { describe, it, expect, vi } from 'vitest'` 与 `"test": "vitest run"`。
  - **方案 B（统一 Bun + `bun.lock` + `bun test`）**：提交 `bun.lock`，CI 与 Docker 均用 `bun install --frozen-lockfile`，零额外测试 runner 依赖。

---

#### `GFR-015` [Medium] — `capabilities.ts` 的 `MediaSource.isTypeSupported` 探测容器错配（`vp9` 用 `video/webm`）与文档现状失真
- **归并来源**：`IMPL-09` (Medium)、`CODE-11` (Medium) — **2/4 独立命中**
- **精确位置**：
  - 文档：`docs/architecture/hardware-acceleration.md:6,39`、`docs/adr/0007-observability-hdr-policy-and-quality-gates.md:11,27`
  - 源码：`apps/web/src/lib/capabilities.ts:7-13,25,40-85`、`crates/transcoder/src/ffmpeg_args.rs:200-215,439-448`
- **根因分析**：
  1. `hardware-acceleration.md:6` 错将 `MediaSource.isTypeSupported()` 写成当前已实现行为，与 `capabilities.ts:82-85` 和同文档第 39 行矛盾。
  2. `VIDEO_PROBES` (`capabilities.ts:10`) 对 `vp9` 用 `video/webm; codecs="vp09.00.41.08"`，而 `ffmpeg_args.rs:213-214,439-448` 将 `hevc`/`av1`/`vp9` 封装为 **fMP4 (`video/mp4`)**；且 `capabilities.ts:58` 当前用 `||` 逻辑，若不改为精确的 `&&` 门控（同时避免误伤原生 WebM DirectPlay），将失效或误伤；`cachedCaps` 缺少测试重置方法。
- **修改建议**：
  - 修正 `hardware-acceleration.md:6`；在 `ADR-0007 §4` 写明 fMP4 `mseMime` 映射表（`hevc`→`video/mp4; codecs="hvc1.1.6.L120.90"`、`av1`→`video/mp4; codecs="av01.0.08M.08"`、`vp9`→`video/mp4; codecs="vp09.00.41.08"`），在 `supports_mse === true` 时对 `hevc`/`av1` 用 `supported && MediaSource.isTypeSupported(mseMime)`、对 `vp9` 允许 `mseMime || webmMime`（或增加独立 `mse_supported` 字段），并导出 `resetCapabilitiesCache()` 供单元测试调用。

---

#### `GFR-016` [Medium] — 网关整片内存缓冲 HLS 分片、`TranscodeManager` 全局写锁竞争与 `FileManager` 阻塞 `std::fs`
- **归并来源**：`DES-10` (Medium)
- **精确位置**：
  - 源码：`crates/server/src/transcoder_client.rs:212-216` (`fetch_job_file`)、`crates/server/src/routes.rs:1782-1788`、`crates/transcoder/src/manager.rs:588-592,712-721,1078-1084`、`crates/server/src/file_manager.rs:147-182,232-246`
- **根因分析**：
  1. `fetch_job_file` 用 `resp.bytes().await` 将整片 `.ts`/`.m4s` 读入 `smp-server` 内存再转发，4K Remux 并发播放时放大内存峰值。
  2. `TranscodeManager` 在每次 FFmpeg 进度更新与每次分片读取 (`resolve_job_file`) 时均获取全局 `self.jobs.write().await` 写锁，串行化所有并发读与任务创建。
  3. `FileManager::resolve_existing` 与 `list_roots` 直接在 Tokio 异步工作线程调用同步阻塞的 `std::fs::canonicalize`/`metadata`，慢速 USB/NFS 挂载抖动会卡死无关请求。
- **修改建议**：
  - `fetch_job_file` / `proxy_hls_file` 改用 `resp.bytes_stream()` 零拷贝流式转发；将每作业 `last_accessed` 改为 `AtomicI64` 使 `resolve_job_file` 降级为 `read().await`；将 `FileManager` 的 `std::fs` 迁移至 `tokio::fs` 或 `spawn_blocking`（可安排在对应稳定性里程碑或作为已知优化项登记）。

---

#### `GFR-017` [Medium] — `playback-pipeline.md` 残余文档漂移（400ms vs 5s `watch` 与 HDR 评估宣称）
- **归并来源**：`CODE-12` (Medium)
- **精确位置**：
  - 文档：`docs/architecture/playback-pipeline.md:6,45`
  - 源码：`crates/transcoder/src/manager.rs:687-692`、`crates/playback/src/lib.rs:174-468`
- **根因分析**：
  - `playback-pipeline.md:45` 仍写"取消任务后 400ms 自动异步删除临时切片目录"，但源码实际通过 `done_rx.wait_for(|done| *done)` 带 5 秒超时同步等待子进程退出后再删（`docker-deployment.md:23` 记录正确）；第 6 行宣称 `smp-playback` 已评估 `HDR 特性`，但 `crates/playback/src/lib.rs` 从未读取 `is_hdr` 或 `supports_hdr`。
- **修改建议**：
  - 在 Phase 5 修正 `playback-pipeline.md:6,45`，与源码及 `ADR-0007` 保持一致。

---

### 2.4 Low（2 项）

---

#### `GFR-018` [Low] — `AbortController` 与 `requestEpochRef` 冗余争议及 `AbortError`/`ErrorBoundary` 契约细化
- **归并来源**：`ZOOM-09` (Low)、`IMPL-11` (Low) — **2/4 独立命中**
- **精确位置**：
  - 文档：`docs/adr/0007-observability-hdr-policy-and-quality-gates.md:25-26`、`docs/research/technology-comparison.md:63-70`
  - 源码：`apps/web/src/lib/api.ts:27-50,109-183`、`apps/web/src/App.tsx`
- **根因分析**：
  - `ZOOM-09` 指出在调用新请求前同步 `prevController.abort()` 并在 `setState` 前检查 `ctrl.signal.aborted` 已足以杜绝乱序覆盖，`requestEpochRef` 属于多余状态；`IMPL-11` 指出需要明确 `api.ts` 支持 `signal?: AbortSignal` 的具体方法（`listLibraries`/`listMedia`/`listFiles`/`getMediaDetail`）、`isAbortError` 静默忽略、`finally` 守卫（防止旧请求 `finally` 提前关掉新请求 loading），以及 `ErrorBoundary` 的 `onReset` 与 `zh`/`en`/`ja` 三语文案键。
- **修改建议**：
  - 在 `ADR-0007 §4` 简化为单一 `AbortController` + `signal.aborted` 守卫（去掉 `requestEpochRef`），并写清 `api.ts` 方法列表、`isAbortError` 静默与 `ErrorBoundary` props/i18n 契约。

---

#### `GFR-019` [Low] — `docs/SITEMAP.md` 行号漂移、`.env.example` 缺失变量及 `openapi.yaml` 遗漏 `TranscodeJob` 字段
- **归并来源**：`CODE-14` (Low)、`IMPL-12` (Low) — **2/4 独立命中**
- **精确位置**：
  - 文档：`docs/SITEMAP.md:113,122-124`、`docs/api/openapi.yaml:568-601`、`docs/architecture/docker-deployment.md:13,30`
  - 源码：`crates/server/src/state.rs:38-69,88,124,147`、`.env.example:1-23`、`crates/core/src/models.rs:455-470`
- **根因分析**：
  - `SITEMAP.md:113` 指向 `state.rs:124`（实为 `allowed_origins` 解析，`RateLimiter` 位于 `state.rs:38-69,147`）；
  - 删除 `config/default.toml` 后 `.env.example` 将成唯一配置模板，但当前漏掉 `SMP_UID`、`SMP_GID`、`SMP_ADMIN_TOKEN`、`SMP_ALLOWED_ORIGINS`、`SMP_TRUST_PROXY`、`SMP_SELF_URL`；
  - `docs/api/openapi.yaml:568-601` 的 `TranscodeJob` Schema 遗漏已在线上返回的 `target` 与 `pid` 字段。
- **修改建议**：
  - Phase 5 同步修正 `SITEMAP.md:113`；在 Phase 8 删除 `config/default.toml` 时同步补全 `.env.example`、`docker-compose.yml` 与 `openapi.yaml`。

---

## 3. 原始发现全量追溯表（46 → 19，零遗漏）

| 审查者 | 原始编号 | 原始定级 | 归并后规范编号 |
| :--- | :--- | :---: | :--- |
| `egm-design` | `DES-01` | Critical | `GFR-002` |
| `egm-design` | `DES-02` | Critical | `GFR-003` |
| `egm-design` | `DES-03` | Critical | `GFR-004` |
| `egm-design` | `DES-04` | High | `GFR-005`, `GFR-012`, `GFR-013` |
| `egm-design` | `DES-05` | High | `GFR-008` |
| `egm-design` | `DES-06` | High | `GFR-009` |
| `egm-design` | `DES-07` | High | `GFR-001` |
| `egm-design` | `DES-08` | High | `GFR-010`, `GFR-011` |
| `egm-design` | `DES-09` | Medium | `GFR-006` |
| `egm-design` | `DES-10` | Medium | `GFR-007`, `GFR-016` |
| `egm-codebase-details` | `CODE-01` | Critical | `GFR-005` |
| `egm-codebase-details` | `CODE-02` | Critical | `GFR-006` |
| `egm-codebase-details` | `CODE-03` | Critical | `GFR-002` |
| `egm-codebase-details` | `CODE-04` | Critical | `GFR-008` |
| `egm-codebase-details` | `CODE-05` | High | `GFR-011` |
| `egm-codebase-details` | `CODE-06` | High | `GFR-007` |
| `egm-codebase-details` | `CODE-07` | High | `GFR-007` |
| `egm-codebase-details` | `CODE-08` | High | `GFR-012` |
| `egm-codebase-details` | `CODE-09` | High | `GFR-001` |
| `egm-codebase-details` | `CODE-10` | Medium | `GFR-013` |
| `egm-codebase-details` | `CODE-11` | Medium | `GFR-015` |
| `egm-codebase-details` | `CODE-12` | Medium | `GFR-017` |
| `egm-codebase-details` | `CODE-13` | Medium | `GFR-002` |
| `egm-codebase-details` | `CODE-14` | Low | `GFR-019` |
| `egm-codebase-details` | `CODE-15` | Low | `GFR-014` |
| `egm-implementation-readiness` | `IMPL-01` | Critical | `GFR-001` |
| `egm-implementation-readiness` | `IMPL-02` | Critical | `GFR-007` |
| `egm-implementation-readiness` | `IMPL-03` | High | `GFR-008` |
| `egm-implementation-readiness` | `IMPL-04` | High | `GFR-005` |
| `egm-implementation-readiness` | `IMPL-05` | High | `GFR-011` |
| `egm-implementation-readiness` | `IMPL-06` | High | `GFR-012` |
| `egm-implementation-readiness` | `IMPL-07` | High | `GFR-006` |
| `egm-implementation-readiness` | `IMPL-08` | Medium | `GFR-013` |
| `egm-implementation-readiness` | `IMPL-09` | Medium | `GFR-015` |
| `egm-implementation-readiness` | `IMPL-10` | Medium | `GFR-014` |
| `egm-implementation-readiness` | `IMPL-11` | Low | `GFR-018` |
| `egm-implementation-readiness` | `IMPL-12` | Low | `GFR-008`, `GFR-019` |
| `egm-zoom-out` | `ZOOM-01` | Critical | `GFR-001` |
| `egm-zoom-out` | `ZOOM-02` | High | `GFR-013` |
| `egm-zoom-out` | `ZOOM-03` | High | `GFR-011` |
| `egm-zoom-out` | `ZOOM-04` | Medium | `GFR-005` |
| `egm-zoom-out` | `ZOOM-05` | Medium | `GFR-014` |
| `egm-zoom-out` | `ZOOM-06` | Medium | `GFR-007` |
| `egm-zoom-out` | `ZOOM-07` | Medium | `GFR-008` |
| `egm-zoom-out` | `ZOOM-08` | Low | `GFR-012` |
| `egm-zoom-out` | `ZOOM-09` | Low | `GFR-018` |

---

## 4. Phase 5 必须拍板的 8 组审查分歧（Reviewer Tension Points）

下表汇总了 `egm-zoom-out`（家庭 1–2 人局域网极简视角）与 `egm-design` / `egm-implementation-readiness`（深度防御与完整规范视角）的 8 处显式分歧，供 Phase 5（`docs/audits/review-resolution.md`）一次性决策收敛：

| # | 审查项 | 分歧焦点 | 选项 A（极简/高 ROI） | 选项 B（完整加固/全端透传） |
| :-: | :--- | :--- | :--- | :--- |
| 1 | `GFR-001` | `force_hdr_tonemap` 去留 | 裁剪开关 + 删死枚举，明确 HDR 客户端直通策略 | 补齐 `tonemap_hdr` + Bookworm `zscale+tonemap=hable` 滤镜链 |
| 2 | `GFR-005` | 限流粒度与反代配置 | 保留 2 桶全局限流，不对 `/playback/sessions` 限流，零 `SMP_TRUST_PROXY` | 修正按 IP 4 桶（`with_connect_info` + XFF 最右 + `429`/`Retry-After`），放宽/排除播放会话 |
| 3 | `GFR-007` | `decode_mode` 落库与 UI 深度 | 仅内存态 + `tracing` 日志（+ 修 `storage` `"queued"` 与文档） | 新增 SQLite 列迁移 + `PlaybackSession` 透传 + HUD 刷新展示 |
| 4 | `GFR-008` | `SMP_INTERNAL_TOKEN` 机制 | 共享卷原子生成 `0600` 随机令牌（免 `SMP_ALLOW_DEV_TOKEN`） | Fail-closed 黑名单补全 `replace-with-strong-random-token` + Compose 透传 + `AppState` 注入 |
| 5 | `GFR-011` | `SafeDnsResolver` 范围 | 仅在 `/servers` & `/servers/test` 入库前做 `lookup_host`（过滤 `fe80::`） | 完整 `reqwest::dns::Resolve`（云元数据 fail-all、双栈过滤 `fe80::`）+ Samba 预解析 |
| 6 | `GFR-012` | Plex PIN 托管优先级 | 延后至 Plex 实际启用前再做（当前仅用 Emby/Jellyfin/Samba） | 完整实现 `(pin_id, client_id)` 绑定 + `POST /servers/test` peek + 成功后 consume |
| 7 | `GFR-013` | 主密钥一致性校验方式 | 放弃 `app_meta` 表，启动试解密 1 条 `media_servers` AES-256-GCM 密文 | 保留 `0004_app_meta.sql` + 域分离指纹，空库允许覆盖 |
| 8 | `GFR-014` | 前端构建/CI 运行时统一 | Docker Stage 1 改 `node:22-bookworm-slim` + `npm ci` + Vitest（共享 `package-lock.json`） | Docker 与 CI 均统一 Bun + `bun.lock` + `bun test` |

> **无分歧必修项（4 名审查者一致支持或直接命中的真实安全/正确性缺陷）**：
> - `GFR-002`（外挂字幕脱离 FFmpeg `argv` 凭据透传 + 移除 transcoder `smp-lan`）
> - `GFR-003`（修复 `SMP_ADMIN_TOKEN` `/files/stream` 越权免鉴权与 SPA 401 锁死矛盾）
> - `GFR-004`（修复 `FileManager` 软链逃逸与删根绕过）
> - `GFR-006`（修复 `TranscoderClient` 将 `400/403/404/409` 吞成 `502`）
> - `GFR-009`（补齐全量 `.kill_on_drop(true)`、超时、并发信号量与目录/上传清理）
> - `GFR-010`（修复 `proxy_media_image` 同源 XSS/OOM 与 `redact_text_secrets` 多头漏脱敏）
> - `GFR-013` 中的原子 `0o600`（`secret.key` 与 Samba `TempAuthFile`）
> - `GFR-015`（`MediaSource.isTypeSupported` fMP4 探测修正）、`GFR-017`（文档漂移）、`GFR-018`（单 `AbortController` + `ErrorBoundary`）、`GFR-019`（SITEMAP/OpenAPI/`.env.example` 同步）。

---

## 5. 合规声明（Phase 4 边界核验）

- 本阶段 4 名 Goldfish 审查者均在只读隔离上下文运行，未共享彼此输出，未执行任何源码、配置或既有文档修改。
- 本阶段仅新增 `docs/audits/goldfish-architecture-review.md` 一份审查报告；所有既有 ADR、架构文档和代码将在 Phase 5 用户批准后再按决议收敛。
