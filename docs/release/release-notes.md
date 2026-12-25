# SmartMediaPlayer — 候选版本发布说明（EGM Phase 11）

- **版本状态**：**`v0.2.0`（正式 `GO` 发布版，详见 [release-checklist.md](./release-checklist.md)）**
- **发布日期**：2026-12-20
- **关联架构决议**：[ADR-0005](../adr/0005-lan-security-and-cors-policy.md)、[ADR-0006](../adr/0006-security-hardening-and-env-config.md)、[ADR-0007](../adr/0007-observability-hdr-policy-and-quality-gates.md)、[ADR-0008](../adr/0008-dto-decoupling-and-optional-gpu-compose.md)

---

## 1. 核心变更亮点（Phase 8 `M0`–`M4`）

### 安全加固与配置收敛（`M0` + `M1`，`ADR-0006`）
- **转码器零上游凭据与网络隔离**：外挂非 VTT 字幕改由网关下载至 `cache/transcode/subtitles/` 本地临时文件再交由转码器转换，杜绝上游 URL/Token 进入 FFmpeg `argv`；转码器新增桥接源白名单校验与 `stderr` 脱敏；`docker-compose.yml` 移除 `smart-media-transcoder` 的 `smp-lan` 挂载，彻底收口至私有内网 `smp-internal`。
- **可选管理员令牌会话 Cookie 闭环**：新增 `GET /api/v1/auth/status`、`POST /api/v1/auth/login`、`POST /api/v1/auth/logout`，签发 `HttpOnly; SameSite=Strict` HMAC 会话 Cookie，并配套三语解锁弹窗 `AdminUnlockModal`；撤除 `/files/stream`、`/media/.../image`、`/extensions/fframes/{clips,assets}/*` 的免鉴权豁免。
- **文件管理器沙箱加固**：`FileManager` 的列表、搜索、删除、重命名与移动全面防越界符号链接，删除软链仅 `unlink` 不删目标，并严禁删除或重命名指向根目录的软链。
- **SSRF、图片代理与脱敏补强**：`proxy_media_image` 强制图片 `Content-Type` 白名单（拒绝 SVG/HTML）、10 MB 流式上限、`X-Content-Type-Options: nosniff` 与 `CSP sandbox`；`redact_text_secrets` 修复为游标递进多头/大小写不敏感脱敏；新增 `SafeDnsResolver`（双栈过滤 `fe80::`、云元数据严格拒接）与 Samba DNS 预解析固定 `-I <ip>`。
- **Plex PIN 后端托管**：`GET /api/v1/servers/plex/pin/{pin_id}` 不再向前端返回 `auth_token`，改为后端按 `(pin_id, client_id)` 暂存并在保存服务器成功后消费。
- **启动密钥校验与限流**：新增 `SMP_INTERNAL_TOKEN` 生产 fail-closed 强校验（拒绝空值、短于 16 字符及占位符）；新增 `Storage::verify_vault_key()` 启动 1 行 AES-256-GCM 验密；`secret.key` 与 Samba 凭据文件改用原子 `0o600` 创建；启用真实 `ConnectInfo` 按客户端 IP 分桶限流（返回 `429` + `Retry-After`，且不限流 `POST /playback/sessions`）。
- **子进程可靠性与清理**：全量 `Command` 启用 `.kill_on_drop(true)` 与显式超时；影院工坊（1）与字幕提取（2）增设并发 `Semaphore`；`cleanup_expired_jobs` 等待进程退出后再删目录并清理 24h 过期字幕缓存。
- **单一环境变量配置**：移除从未在运行期解析的 `config/default.toml`，补齐 `.env.example` 与 `docker-compose.yml` 全量变量。

### 转码可观测性、状态码保真与 HDR 策略（`M2`，`ADR-0007 §1–3`）
- **全链路 `DecodeMode` 可观测**：新增 `DecodeMode`（`remux_copy` / `full_hw` / `hybrid_cpu_decode` / `software`）与 SQLite 迁移 `0004_transcode_decode_mode.sql`；`PlaybackSession` 暴露 `decode_mode` 与 `fallback_used`，播放器诊断面板打开时实时刷新展示，设置页同步显示。
- **转码状态码精确透传**：`TranscoderClient` 修复状态码吞并缺陷，精确将 `400/403/404/409` 透传给前端（并发超限不再误报 `502`）。
- **模型清理与 HDR 直通策略**：移除死枚举 `DecisionReason::HdrRequiresToneMappingOrTranscode` 与未使用的 `TranscodeStatus::Queued`（修订 `AGENTS.md §11`），明确 HDR10 默认直通/无损 fMP4 封装交由客户端 GPU 色调映射。

### 前端工程化、CI 门禁与运行时统一（`M3` + `M4`，`ADR-0007 §4–5`）
- **前端质量基线**：引入 `vitest` + `happy-dom`（4 文件 / 11 项单测）、开启 `tsconfig.json` `noUnusedLocals`/`noUnusedParameters`、`capabilities.ts` 增加显式 fMP4 MSE 探测、`App.tsx` 收敛为单一 `AbortController`、新增三语 `ErrorBoundary`。
- **工具链与 CI 对齐**：`docker/app.Dockerfile` Stage 1 从 Bun 统一为 `node:22-bookworm-slim` + `npm ci`；新增 `rust-toolchain.toml`（`1.91.1`）与 `.github/workflows/ci.yml`；扩充 `integration_playback.rs` 至 3 组端到端集成测试（Rust 全量 53 项通过）。

---

## 2. 破坏性变更与升级必做项（Breaking Changes）

1. **`SMP_INTERNAL_TOKEN` 强制强密钥（必须配置）**：
   - 旧部署若在 `.env` 中留空或使用 `change-me-in-env-file` / `smp-dev-internal-token` / `replace-with-strong-random-token`，新容器启动时将**主动拒绝启动并报错退出**。
   - **升级前必做**：执行 `openssl rand -hex 32` 生成强随机令牌写入 `.env` 的 `SMP_INTERNAL_TOKEN=`。
2. **移除 `config/default.toml`**：不再挂载或读取 TOML 配置文件，全部配置以 `.env` 与 `docker-compose.yml` 为准。
3. **管理员鉴权行为收紧**：若在 `.env` 启用了 `SMP_ADMIN_TOKEN`，首次访问 Web UI 将弹出管理员解锁弹窗（签发 `HttpOnly` Cookie），不再放行未登录直接访问 `/files/stream`、`/media/.../image` 与工坊成片。
4. **数据库自动前滚迁移**：首次启动将自动执行 `0004_transcode_decode_mode.sql`（为 `transcode_jobs` 增加 `decode_mode` 列并清理历史 `'queued'` 记录），**升级前请先备份 `./data/smart_media_player.db`**。

---

### `v0.2.0` 独立审查闭环修复与群晖 Jellyfin 大库专项优化
- **阻断级与高危安全补全（`CQR-001`–`004`、`CQR-012`、`CQR-013`）**：Samba `smbclient -c` 强拒 `;` 与删除通配符 `*`/`?`；`proxy_hls_file` 与 `fetch_job_file` 实施单段文件名白名单防转码器路径穿越；对无效 `X-Admin-Token`/`Bearer` 头施加按 IP 限流并关闭 `/auth/status` 头令牌爆破预言机；将生产回环/内部主机 SSRF 防护透传至 `SafeDnsResolver`、HTTP 重定向策略与 Samba 校验；Emby/Jellyfin/Plex 校验上游路径段 ID；直连流代理补 `nosniff`/`CSP` 并拦截 HTML/SVG。
- **前端实机可用性修复（`CQR-005`–`008`、`CQR-014`、`CQR-019`、`CQR-020`）**：`capabilities.ts` 对缩放分辨率 `Math.round()` 彻底消除 Windows 11 分数缩放 `HTTP 422`；修复 Plex PIN 授权表单 `required` 阻断保存与 WebDAV/Samba 红框误渲染重复表单；修复 `AdminUnlockModal`/`ErrorBoundary` 浅色主题按钮隐形并补全 `overlay` 与错误日志；修复 `App.tsx` 中断加载更多锁死 `loadingMore`、`FileManagerPanel`/`MediaDetailModal` `AbortController`、`VideoPlayer` 250ms 监听抖动与 `vtt.ts` Tab 切分。
- **后端并发、播放与运维韧性（`CQR-009`–`011`、`CQR-015`–`018`、`CQR-022`–`024`、`ADR-0008`）**：`get_playback_session` 释放读锁后再跨网查 `get_job`；`render_temp_intro` 复用单并发信号量；`smp-hardware` 探测补 10s 超时与 `kill_on_drop`；`/hardware/refresh` 加限流；修复 `max_transcode_height` 生效与烧录字幕 `-ss` PTS 偏移；复用 `parse_byte_range`；两服务补 `SIGTERM`/`SIGINT` 优雅停机；DTO 迁至 `smp-core` 解耦 `smp-server -> smp-transcoder`；拆出可选 `docker-compose.vaapi.yml` 实现无 GPU 零改配置启动，Dockerfile 加 `--locked` 与可选 `CARGO_MIRROR=rsproxy-sparse` 加速。
- **群晖 Jellyfin 8.5 万条大库访问优化**：对非文件夹递归列表改用 `EnableTotalRecordCount=false` + `limit + 1` 翻页探测免全表 `COUNT(*)`，并为 `JellyfinAdapter` 增加 `Semaphore(2)` 并发控制与 60s 媒体库列表缓存，避免首页并发请求拖垮群晖 SQLite。

### `v0.2.0` 后续增强（2026-12-22 – 2026-12-25）
- **文件夹原貌视图与完整直达分页**：新增 `folder_mode` 开关（Emby/Jellyfin 传 `Recursive=false`，完整展示磁盘子目录与未刮削视频）、每页 `60/120/200` 条切换与任意页码直达跳转；修正 Jellyfin 10.10.x 在 `EnableTotalRecordCount=false` 时页数误判。
- **零硬件开销高级搜索与本地文件增强**：全 5 大适配器统一支持 `-排除词`、`ext:<格式>` 扩展名筛选与静态 $O(1)$ 简繁中文互通（含上游繁转简自动回退）；前端新增最近 10 条本地搜索历史、纯 React 安全高亮（`HighlightText`）、一键「打开所在目录」、可折叠「筛选」快捷栏，以及本地挂载目录即时筛选（全部/视频/字幕）与排序（名称/大小/修改时间）。
- **启动自动归档遗留审计记录**：`Storage::expire_stale_transcode_jobs()` 在 `smp-server` 启动时自动将上次重启遗留的 `preparing/running` 转码审计记录归档为 `expired`（幂等、零表结构变更）。
- **UI/UX 与 WCAG 2.1 AA 无障碍全面打磨**：6 套主题对比度全面校准至 WCAG 2.1 AA（≥ 4.5:1）；恢复按钮手型指针并统一 `:focus-visible` 键盘焦点环；支持 `prefers-reduced-motion` 减少动画、全站弹窗 `Esc` 关闭与滚动锁定、去除媒体库重复搜索框、移动端一键搜索入口、海报骨架屏与播放器主题色统一（测试基线扩充至 **54 Rust + 18 Vitest**）。

---

## 3. 已知延后项透明披露（`v0.3.0`）

详见 [known-issues.md](../qa/known-issues.md) 与 [next-version-plan.md](../development/next-version-plan.md)：`GFR-016` 流式分片/无锁心跳/`spawn_blocking` 优化、`VideoPlayer`/`App` 超大组件拆分与 ESLint/组件单测、PGS/WebM/AV1 实片样本补测。
