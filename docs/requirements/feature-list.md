# SmartMediaPlayer 功能清单（EGM Phase 1 Feature List）

> **治理模式**：EGM Mode B — **Phase 1** · 关联需求文档：[requirements-analysis.md](./requirements-analysis.md)  
> **状态口径**：`Approval` 严格区分 `Confirmed` 与 `Proposed`；`Real Status` 严格对应 [docs/SITEMAP.md](../SITEMAP.md) 源码实核结果。

| REQ-ID | 领域 | 功能项 | 优先级 | Approval | Real Status（代码实核） | 目标周期 |
| :--- | :--- | :--- | :---: | :---: | :---: | :--- |
| `REQ-F-001` | 媒体源 | Emby / Jellyfin / Plex / WebDAV / Samba 五大独立适配器 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-002` | 媒体源 | 非 root 无特权 Samba SMB2/3 接入（`smbclient -D` + `0600` authfile） | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-003` | 浏览体验 | 文件夹/平铺双模式、6 维排序、3 种布局视图与分页加载 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-004` | 搜索 | 多词 AND 范围搜索（当前目录/当前服务器/全部）与 Samba/WebDAV BFS 边扫边搜 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-005` | 播放引擎 | 三级可观测播放决策（Direct Play → Remux → Transcode） | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-006` | 播放引擎 | 非 MP4 专项优化（H.264/HEVC/AV1 Profile 门控、老旧容器转码、HLS AAC 转换、Samba 顺序桥接） | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-007` | 硬件加速 | Linux `/dev/dri` 单帧实测验证 + 全 VAAPI → 混合 VAAPI → `libx264` 自动回退 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-008` | 播放器 | 原生 `<video>` + Shaka MSE 串行生命周期、HLS 拖拽定位与 `3014/3015` 降级 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-009` | 播放器 | 暂停心跳保活与切回前台/久停后断流静默自恢复 | P1 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-010` | 字幕 | WebVTT/SRT/ASS 侧挂渲染（去 BOM/全量/偏移/字号）+ 文本(libass)/图形(overlay)双轨硬烧录 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-011` | 播放器 | 连播队列、4 种结束行为、中/英/日三语与 6 套主题 | P1 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-012` | 文件管理 | 服务器 API 元数据编辑删除 + 受限沙箱本地目录 CRUD 与二次确认删除 | P1 | `Confirmed` | `Implemented` | Baseline |
| `REQ-F-013` | 可选扩展 | 影院工坊（≤200MB 短视频流式上传渲染导出 + 可选 `fframes` 片头隔离） | P2 | `Confirmed` | `Implemented` | Baseline |
| `REQ-SEC-001` | 安全 | AES-256-GCM 凭据密文落库、`0600` 密钥、日志与 `stderr` 全量脱敏 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-SEC-002` | 安全 | SSRF 防护（IPv4 + IPv4-mapped/compatible IPv6 + 逐跳重定向复核） | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-SEC-003` | 安全 | 浏览器与 FFmpeg 凭据零暴露（全源统一内网桥接 + 单会话 `X-Bridge-Token`） | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-SEC-004` | 安全 | 严格 CORS 白名单（移除 `Any`）+ 可选 `SMP_ADMIN_TOKEN` 管理鉴权 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-SEC-005` | 安全 | 转码取消 `session_id` 强校验、常量时间令牌比较与 `8081` 内网隔离 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-PERF-001` | 性能 | Emby/Jellyfin 列表轻量字段（8.5 万库 ~1.8s）、45s 超时与友好中文报错 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-PERF-002` | 可靠性 | 原子并发上限、共享总超时、退出信号同步删缓存、孤儿清扫、会话 TTL | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-OPS-001` | 部署 | Docker Compose 双容器非 root、健康检查、持久化挂载与 BuildKit 缓存 | P0 | `Confirmed` | `Implemented` | Baseline |
| `REQ-SEC-006` | 安全加固 | Plex PIN `auth_token` 后端托管不经浏览器回传 | P1 | `Proposed` | `Not Implemented` | Next Cycle |
| `REQ-SEC-007` | 安全加固 | `SMP_INTERNAL_TOKEN` 缺省弱口令拒绝启动（生产 fail-closed） | P1 | `Proposed` | `Not Implemented` | Next Cycle |
| `REQ-SEC-008` | 安全加固 | 按 IP 独立限流并覆盖删除/上传/渲染/会话创建 | P1 | `Proposed` | `Partial` | Next Cycle |
| `REQ-SEC-009` | 安全加固 | 主密钥指纹防丢失重建误覆盖 + 无 umask 窗口原子写 `0600` | P2 | `Proposed` | `Partial` | Next Cycle |
| `REQ-SEC-010` | 安全加固 | DNS 解析后 IP 复核（防 DNS 重绑定） | P2 | `Proposed` | `Partial` | Next Cycle |
| `REQ-F-014` | 配置治理 | 统一 `config/default.toml`（真实加载解析或移除统一为 `.env`） | P2 | `Proposed` | `Not Implemented` | Next Cycle |
| `REQ-F-015` | 播放引擎 | 补齐 HDR / 帧率决策策略 | P2 | `Proposed` | `Partial` | Next Cycle |
| `REQ-F-016` | 转码调度 | 决定 `TranscodeStatus::Queued` 真实排队或精简枚举 | P3 | `Proposed` | `Partial` | Next Cycle |
| `REQ-OPS-002` | 可观测性 | `TranscodeJob` 新增 `decode_mode` 字段区分全硬解/混合 VAAPI/软解 | P2 | `Proposed` | `Not Implemented` | Next Cycle |
| `REQ-OPS-003` | 前端工程 | 引入 Vitest、React `ErrorBoundary`、`AbortController` 与严格未使用变量检查 | P2 | `Proposed` | `Not Implemented` | Next Cycle |
| `REQ-OPS-004` | 工程基建 | GitHub Actions CI、`rust-toolchain.toml` 与语义化 Git 标签 | P1 | `Proposed` | `Not Implemented` | Next Cycle |
| `REQ-OPS-005` | 质量保障 | 补齐 Remux/Transcode/取消集成测试及 PGS/WebM/AV1 实片验证 | P2 | `Proposed` | `Partial` | Next Cycle |
| `REQ-OPS-006` | 前端探测 | `capabilities.ts` 增加 `MediaSource.isTypeSupported` 校验 | P2 | `Proposed` | `Not Implemented` | Next Cycle |

---

## 汇总统计

- **已确认基线需求（`Confirmed`）**：21 项（全部 `Implemented`）
- **待审批提案需求（`Proposed`）**：13 项（4 项 `Partial`，9 项 `Not Implemented`）
