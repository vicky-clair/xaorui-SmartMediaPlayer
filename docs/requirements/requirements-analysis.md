# SmartMediaPlayer 需求分析文档（EGM Phase 1）

> **治理模式**：EGM Mode B — **Phase 1（需求分析）**  
> **基线输入**：[AGENTS.md](../../AGENTS.md)、[ADR-0001..0005](../adr/)、[docs/SITEMAP.md](../SITEMAP.md)（`main@a572e7d`）、[2026-12-08 审计与复审记录](../audits/2026-12-08-development-audit.md)  
> **文档日期**：2026-12-15  
> **状态说明**：严格区分 **`Confirmed`（已确认基线需求）** 与 **`Proposed`（待用户审批的治理/增强提案）**；本阶段**零源码修改**。

---

## 1. 产品定位、用户画像与运行边界

### 1.1 目标定位
SmartMediaPlayer 是一款**独立、自托管、面向局域网家庭影院场景的 Web 媒体播放器**，以 Docker Compose 双容器运行于 Linux 服务器（如 NAS / 迷你主机），为 Windows 11 Edge/Chrome 等现代桌面浏览器提供跨 Emby、Jellyfin、Plex、WebDAV、Samba(SMB2/3) 的统一浏览、搜索、播放、硬件转码与可选文件整理体验，而不替代原媒体服务器。

### 1.2 核心运行约束
- **部署平台**：Docker Compose on Linux（默认 `smart-media-player` + `smart-media-transcoder`，可选 `/dev/dri` 核显或 NVIDIA GPU，无 GPU 时必须支持纯 CPU 软编降级）。
- **主客户端**：Windows 11 Microsoft Edge / Google Chrome（兼顾其他现代标准浏览器）。
- **网络假设**：默认部署于可信家庭局域网（不面向公网暴露），但**不得将局域网等同于无约束信任**（须防范跨源恶意网页攻击、SSRF、路径逃逸、令牌泄露与越权取消作业，见 `ADR-0005`）。

### 1.3 显式非目标（Non-Goals）
依据 `AGENTS.md §2` 及 `ADR-0002`–`ADR-0005` 修正边界，以下明确排除在范围之外：
- 替代 Emby / Jellyfin / Plex 成为媒体库刮削与元数据中心；
- 直接访问或修改 Emby / Jellyfin / Plex 内部数据库；
- 在播放/转码过程中修改原始媒体文件或向原媒体库写入转码临时切片；
- 将 `fframes` 变为常规播放、直通、封装或转码的前置依赖；
- 自研视频编解码器或在浏览器从零实现解码器；
- 对宿主机/局域网暴露转码器控制端口（`8081`）或挂载 Docker Socket / 宿主机根目录。

---

## 2. 功能性需求（Functional Requirements）

### 2.1 多媒体源接入与隔离（Confirmed）

| REQ-ID | 需求描述 | 确认状态 | 实核现状 | 来源依据 | 验收标准 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `REQ-F-001` | 支持通过相互隔离的独立适配器接入 **Emby、Jellyfin、Plex、WebDAV、Samba (SMB2/3)** 五类媒体源，统一映射至厂商无关领域模型。 | `Confirmed` | Implemented | `AGENTS.md §6-7`, `ADR-0001..0003` | 5 个适配器独立成 crate；前端零厂商 API 路径与私有 DTO；支持连通性测试与新增/删除。 |
| `REQ-F-002` | Samba 共享访问须在非 root 容器内无特权完成（`smbclient` 结构化参数 + 0600 临时凭据文件），免疫含空格、中文及 `;` 的目录名。 | `Confirmed` | Implemented | `ADR-0003`, `ADR-0004` | 无需 `CAP_SYS_ADMIN` 挂载；密码绝不进入 `argv`；`-D` 原生切目录解析准确。 |
| `REQ-F-003` | 支持跨多源并发浏览媒体库、文件夹层级/平铺双模式、多维排序（名称/添加/修改/上映/评分/时长 × 升降序）、三套视图（网格/紧凑/详细列表）及分页加载。 | `Confirmed` | Implemented | `ADR-0003`, `ADR-0004` | 列表查询走轻量字段避免 8.5 万条大库超时；分页与视图偏好本地持久化。 |
| `REQ-F-004` | 支持空格分词多关键词 AND 范围搜索（`当前目录` / `当前服务器` / `全部媒体源`），同时匹配标题、原名、剧集名与路径，Samba/WebDAV 采用边扫边搜避免前置截断。 | `Confirmed` | Implemented | `ADR-0004` | 中文关键词权重优先；不因单目录文件过多漏搜深层或同级目录。 |

### 2.2 三级播放策略与非 MP4 兼容（Confirmed）

| REQ-ID | 需求描述 | 确认状态 | 实核现状 | 来源依据 | 验收标准 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `REQ-F-005` | 播放决策引擎须按 `Direct Play → Remux → Transcode` 优先级输出可观测决策（含 `method`、`reason`、`explanation`、`acceleration`、`subtitle_mode`）。 | `Confirmed` | Implemented | `AGENTS.md §8` | 每次创建会话返回机器可读 `reason` 与可读说明；能直通时不转码，能无损封装时不重编码视频。 |
| `REQ-F-006` | 对浏览器无法硬/软解的非标准编码与 Profile（H.264 4:4:4/4:2:2/10-bit、HEVC/AV1 4:4:4/4:2:2/12-bit）及老旧容器（AVI/RM/RMVB/WMV/ASF/OGG/MPG/VOB/3GP）自动走服务端转码；保留 HEVC Main 10 无损 fMP4 (`hvc1`) 封装；HLS Remux 对 Opus/FLAC/Vorbis/AC3/DTS/TrueHD/PCM 自动转 48kHz AAC。 | `Confirmed` | Implemented | `AGENTS.md §8`, `6580ec7`, `74e4607` | 非 MP4 无需转换原文件即可顺畅播放；Samba 非 MP4 顺序桥接免尾部空读（起播 ≤2s）。 |
| `REQ-F-007` | 服务端硬件加速须经 FFmpeg 单帧实测验证后才推荐（支持 Intel/AMD VAAPI、QSV、NVENC 架构）；转码按「全链路 VAAPI → 混合 VAAPI → 软件 `libx264`」两级自动回退并如实上报 `fallback_used`。 | `Confirmed` | Implemented | `AGENTS.md §10` | 无 GPU 可正常运行；未验证设备标 `verified: false`；对不支持硬解的编码直接走混合 VAAPI 减少起播延迟。 |

### 2.3 浏览器影院播放、跳转、保活与字幕（Confirmed）

| REQ-ID | 需求描述 | 确认状态 | 实核现状 | 来源依据 | 验收标准 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `REQ-F-008` | 浏览器播放器支持原生 `<video>` 与 Shaka Player MSE，提供播放/暂停、拖拽与点击进度条、音量、全屏、倍速、音轨/清晰度切换、断点续播与上游进度同步。 | `Confirmed` | Implemented | `AGENTS.md §9`, `ADR-0004` | Shaka 销毁/重建严格串行无 `Shaka 3015` 竞态；Remux 遇 `3014/3015` 自动降级 1080p 转码一次；大 FLV 起播支持长轮询免 `Shaka 1001`。 |
| `REQ-F-009` | 暂停期间周期性上报保活刷新转码任务 `last_accessed`；页面重新可见或长时间暂停后恢复播放若流已过期，静默重建会话并无缝续播。 | `Confirmed` | Implemented | `8d08615` | 暂停超 30 分钟后点击继续播放可自动恢复，不报死错误。 |
| `REQ-F-010` | 支持文本字幕（WebVTT/SRT/ASS，去 UTF-8 BOM、还原 `\N`/`\h`、全量/精简显示、偏移与字号调节）侧挂渲染，以及文本字幕（`libass subtitles=`）与内封图形字幕（`overlay`）服务端硬烧录；无法烧录时必须显式报错，严禁静默丢字幕。 | `Confirmed` | Implemented | `AGENTS.md §8-9`, `ADR-0004`, `74e4607` | 烧录请求若缺有效字幕源返回 4xx/5xx，绝不返回 `burn_in` 同时 `-sn`。 |
| `REQ-F-011` | 支持播放列表上/下一集、单集重播及 4 种持久化结束行为（`auto_next` / `replay` / `return_back` / `stay`），以及中/英/日三语界面与 6 套主题。 | `Confirmed` | Implemented | `ADR-0003`, `ADR-0004` | 设置跨刷新持久化；不中断正常播放流程。 |

### 2.4 文件管理与可选影院工坊（Confirmed）

| REQ-ID | 需求描述 | 确认状态 | 实核现状 | 来源依据 | 验收标准 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `REQ-F-012` | 提供双模式文件管理：模式 A 调用上游 API 编辑/删除/刷新；模式 B 管理 `SMP_MEDIA_ROOTS` 沙箱内挂载目录（列表/递归搜索/新建/改名/移动/流式预览/带 `confirm: true` 二次确认永久删除）。 | `Confirmed` | Implemented | `ADR-0002`, `ADR-0004` | `canonicalize` 防符号链接逃逸；禁止删除或重命名根目录。 |
| `REQ-F-013` | 可选影院工坊支持在未安装 `fframes` 时优雅降级，并支持 200MB 以内本地短视频流式上传、服务端 VAAPI/软编导出（可选拼接 6s 片头）、封面生成、在线播放与附件下载。 | `Confirmed` | Implemented | `AGENTS.md §15`, `ADR-0004` | 流式读取即限流不先落盘；导出完毕清理临时上传文件。 |

### 2.5 治理与功能增强提案（Proposed — 待用户审批）

| REQ-ID | 需求描述 | 确认状态 | 实核现状 | 来源依据 | 关联问题 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `REQ-F-014` | 明确并落地 `config/default.toml` 处理策略：要么在启动时真实解析 TOML 并允许环境变量覆盖，要么移除未解析的 TOML 统一为 `.env` 配置体系。 | `Proposed` | Not Implemented | Phase 0 实核 | `OQ-002` |
| `REQ-F-015` | 决策引擎评估 HDR（`is_hdr` / `supports_hdr`）与帧率上限策略（明确是否做色调映射或透传）。 | `Proposed` | Partial（仅模型） | `AGENTS.md §8.4`, 审计 M-01 | `OQ-003` |
| `REQ-F-016` | 明确转码超并发行为：实现真实的 `Queued` 等待队列，或移除未使用的 `TranscodeStatus::Queued` 枚举保持快速失败 `409 Conflict`。 | `Proposed` | Partial（仅枚举） | 审计 M-19 | `OQ-004` |

---

## 3. 安全与合规需求（Security Requirements）

| REQ-ID | 需求描述 | 确认状态 | 实核现状 | 来源依据 | 关联问题 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `REQ-SEC-001` | 所有上游媒体服务器密码与令牌以 AES-256-GCM（`v1:` 前缀）密文落库；主密钥文件权限 `0600`；日志、API 响应与 FFmpeg `stderr` 严禁包含明文凭据。 | `Confirmed` | Implemented | `AGENTS.md §12-13`, `74e4607` | — |
| `REQ-SEC-002` | SSRF 校验阻断 `file://`、内嵌 userinfo、云元数据主机名与 IPv4/IPv6（含 IPv4-mapped/compatible IPv6）链路本地与云元数据地址，且 HTTP 重定向逐跳复核。 | `Confirmed` | Implemented | `AGENTS.md §13`, `74e4607` | — |
| `REQ-SEC-003` | 浏览器与 FFmpeg 进程均不接触上游媒体服务器令牌：浏览器仅拿会话路径，FFmpeg 统一经内网桥接端点 + 单会话 256-bit 随机 `X-Bridge-Token` 拉流。 | `Confirmed` | Implemented | `AGENTS.md §9,13`, `ADR-0005` | — |
| `REQ-SEC-004` | 严格收敛 CORS（禁止 `allow_origin(Any)`，仅同源 + `SMP_ALLOWED_ORIGINS` 白名单 + 本地开发源），并提供可选管理令牌鉴权中间件（`SMP_ADMIN_TOKEN`）。 | `Confirmed` | Implemented | `ADR-0005` | `OQ-001` |
| `REQ-SEC-005` | 转码取消端点强制校验归属 `session_id`；内网鉴权统一采用常量时间比较；转码控制端口 `8081` 仅私有内网可见。 | `Confirmed` | Implemented | `AGENTS.md §11,13`, `74e4607` | — |
| `REQ-SEC-006` | **Plex PIN OAuth 令牌后端托管**：`GET /servers/plex/pin/{pin_id}` 不再向前端返回 `auth_token`，由后端按 `pin_id` 暂存并在创建服务器时消费。 | `Proposed` | Not Implemented | 审计 M-04 | `OQ-005` |
| `REQ-SEC-007` | **`SMP_INTERNAL_TOKEN` 生产防弱口令启动门禁**：未配置或仍为占位常量 `change-me-in-env-file` / `smp-dev-internal-token` 时拒绝启动（除非显式开发模式开关）。 | `Proposed` | Not Implemented | 审计 M-11 | `OQ-006` |
| `REQ-SEC-008` | **按 IP 独立限流并扩展覆盖面**：将限流从单一全局桶升级为按客户端 IP 分桶，覆盖文件删除、工坊上传/渲染与播放会话创建等高开销/破坏性端点。 | `Proposed` | Partial | `AGENTS.md §13`, 审计 M-05 | `OQ-007` |
| `REQ-SEC-009` | **主密钥指纹防静默丢失与无 umask 窗口创建**：在 SQLite 存储主密钥不可逆指纹以识别密钥丢失重建，并以原子 `0600` 权限创建 `secret.key`。 | `Proposed` | Partial | 审计 M-06 | `OQ-006` |
| `REQ-SEC-010` | **DNS 解析后 IP 复核防 DNS 重绑定**，并在可能时约束 FFmpeg 上游重定向目标。 | `Proposed` | Partial | 审计 H-02/M-10 | `OQ-007` |

---

## 4. 非功能、性能与运维工程需求（Non-Functional & Ops Requirements）

| REQ-ID | 需求描述 | 确认状态 | 实核现状 | 来源依据 | 关联问题 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `REQ-PERF-001` | 8.5 万+ 条目大库列表分页与排序（含按时长排序）在轻量化字段下应在常规局域网 2~5s 内返回，适配器超时 45s，超时/断连返回中文友好脱敏提示。 | `Confirmed` | Implemented | `a572e7d` | — |
| `REQ-PERF-002` | 转码并发上限须在单写锁内原子校验与占位；全回退链路共享单一总超时截止时间；取消作业等待 FFmpeg 退出后再清理临时目录；启动自动清扫孤儿目录；播放会话带 4h TTL 与 256 上限。 | `Confirmed` | Implemented | `AGENTS.md §11`, `74e4607` | — |
| `REQ-OPS-001` | Docker Compose 双容器支持一键启停、健康检查、非 root 运行、持久化挂载及 BuildKit 缓存加速；容器重建不丢失数据库与配置。 | `Confirmed` | Implemented | `AGENTS.md §14` | — |
| `REQ-OPS-002` | **转码可观测性补强**：为 `TranscodeJob` 增加 `decode_mode` 字段（`full_hw` / `hybrid_cpu_decode` / `software` / `remux_copy`），如实展示全硬解与混合 VAAPI 差异。 | `Proposed` | Not Implemented | 审计 M-14 | `OQ-008` |
| `REQ-OPS-003` | **前端工程稳健化**：引入 Vitest 单元测试框架、React `ErrorBoundary`、`AbortController` 请求取消守卫、开启 `noUnusedLocals/Parameters` 并评估拆分超大组件。 | `Proposed` | Not Implemented | 审计 M-08 | `OQ-009` |
| `REQ-OPS-004` | **自动化 CI 门禁与发布基线**：新增 GitHub Actions CI（`fmt` / `clippy -D warnings` / `cargo test` / 前端 `lint` & `build`）、固定 `rust-toolchain.toml` 与语义化 Git 标签。 | `Proposed` | Not Implemented | `AGENTS.md §19`, 审计 P3 | `OQ-010` |
| `REQ-OPS-005` | **补齐集成测试与兼容矩阵待测项**：扩展 Remux / Transcode / 取消 / 回退集成测试，并在条件具备时实测 PGS 图形字幕、WebM、AV1 真实样本。 | `Proposed` | Partial | `AGENTS.md §17`, Phase 0 | `OQ-010` |
| `REQ-OPS-006` | **客户端能力探测增强**：在 `capabilities.ts` 中针对 MSE/Remux 场景补充 `MediaSource.isTypeSupported` 校验，减少假阳性直通/封装。 | `Proposed` | Not Implemented | 审计复审 B.1 | `OQ-009` |
