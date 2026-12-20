# 媒体服务器与网络共享适配器架构

## 1. 隔离与统一契约原则

- **五大独立适配器严格隔离**：
  - `crates/emby`（`smp-emby`）：仅包含 Emby REST API 逻辑。
  - `crates/jellyfin`（`smp-jellyfin`）：仅包含 Jellyfin REST API 逻辑（ADR-0002）。
  - `crates/plex`（`smp-plex`）：仅包含 Plex API 与 PIN 认证逻辑。
  - `crates/webdav`（`smp-webdav`）：仅包含 RFC 4918 WebDAV 协议逻辑（ADR-0003）。
  - `crates/samba`（`smp-samba`）：仅包含无特权 `smbclient` SMB2/SMB3 逻辑（ADR-0003）。
- **零厂商结构泄漏**：所有厂商 JSON/XML 均在适配器内部转为统一领域模型 `MediaItem` / `Library` / `MediaSource`，前端绝不直接请求厂商接口或接触凭据。
- **全局唯一复合标识**：所有外部条目 ID 必须与内部 `server_id`（UUID）组合使用，绝不假设不同服务器的条目 ID 全局唯一。
- **局域网直连防代理**：公共客户端工厂 `build_safe_http_client`（`crates/adapters/src/lib.rs`）对每一跳重定向执行 SSRF 校验，并显式调用 `.no_proxy()` 防止宿主机 HTTP 代理误劫持局域网媒体流量。

---

## 2. 统一多关键词搜索与多源并发聚合

- **分词与高区分度主词策略**（`crates/adapters/src/lib.rs`）：
  - `split_search_tokens` 支持中英文空格多词拆分（如 `"1982 招新"` → `["1982", "招新"]`），执行标题、原名、剧集名与文件路径的联合 AND 匹配。
  - 针对仅支持单关键词查询的上游接口（Emby/Jellyfin/Plex），`primary_search_term` 按区分度权重（非 ASCII 中文/日文字符权重 3 > 字母 2 > 数字 1）选取主词拉取候选，再在本地做多词精准过滤与分页。
- **多服务器并发与独立超时**（`crates/server/src/routes.rs`）：
  - `/api/v1/libraries` 与 `/api/v1/media` 使用 `tokio::task::JoinSet` 并发请求多台服务器，并设置单源独立超时（媒体库 15s、列表 20s、搜索 30s），Emby/Jellyfin 适配器 HTTP 超时放宽至 45s；列表查询仅拉取轻量字段（移除 `MediaSources`/`Overview`/`Genres` 大表关联），并在超时/断连时通过 `format_upstream_http_error` 返回脱敏中文友好提示。
  - 条目详情（120s TTL）与硬件报告（30s TTL）采用内存缓存，变更/刷新时即时失效。

---

## 3. 各适配器技术要点

### Emby 适配器（`crates/emby`）
- 支持账号密码（`POST /emby/Users/AuthenticateByName`）与 API Key（`X-Emby-Token`）。
- 浏览与搜索：始终传递 `EnableTotalRecordCount=true` 并对总数做兜底修正；搜索时自动启用 `Recursive=true` 且包含 `Movie,Series,Video,Episode,Folder`。
- 支持元数据编辑、授权删除、扫库触发、播放开始/进度/停止同步与无凭据流/字幕/海报代理。

### Jellyfin 适配器（`crates/jellyfin`，ADR-0002）
- 使用 `Authorization: MediaBrowser ...` + `X-MediaBrowser-Token`，兼容 Jellyfin 10.8–10.10+。
- 浏览、多词递归搜索、`EnableTotalRecordCount=true`、元数据编辑/删除、扫库与播放进度同步逻辑独立实现。

### Plex 适配器（`crates/plex`）
- 持久化稳定 `X-Plex-Client-Identifier`，支持现代 **Plex PIN OAuth**（`https://plex.tv/api/v2/pins`）及局域网 `X-Plex-Token` 接入。
- 支持媒体库浏览、文件夹模式、多词搜索、时间线进度回传（`/:/timeline`）、元数据编辑与删除。

### WebDAV 适配器（`crates/webdav`，ADR-0003）
- 纯 Rust `reqwest` 实现（`PROPFIND` Depth:1、`MOVE`、`DELETE`、`GET`），支持 Basic Auth 与匿名访问。
- 60 秒目录列表缓存（刷新/改名/删除立即失效）；搜索时采用 **BFS 边扫边搜**（深度 4、8 并发目录、同时命中文件夹与视频文件，取消过滤前 500 条硬截断）。
- 自动发现同目录外挂字幕（`.vtt`/`.srt`/`.ass`/`.ssa`/`.sub`），支持 HTTP 206 Byte-Range 直通，主视频流转码统一经内网 `X-Bridge-Token` 桥接拉流。

### Samba (SMB2/SMB3) 适配器（`crates/samba`，ADR-0003）
- 在非 root 容器内通过 Debian `smbclient` 实现无特权访问（无需 `CAP_SYS_ADMIN` 挂载）。
- 严格校验 `smb://主机[:端口]/共享名[/子目录]`（屏蔽云元数据 IP、路径穿越与非法控制字符）；凭据仅写入 `0600` 进程级临时文件并在 Drop 时自动销毁。
- **防分号目录注入与精确解析**：
  - `list_dir` 与 `open_file_stream` 统一使用原生 `-D <目录>` 参数定位工作目录，彻底避免目录名含 `;`（如 `&amp;`）时被 `-c "cd ...; ls"` 截断造成误列根目录与无限递归。
  - `parse_smb_ls_output` 从行尾精确剥离 7 个空白分隔字段（属性、大小与 5 段 ctime 日期），避免目录大小为 `0` 时误匹配时间戳中的 `0` 导致目录名粘连。
- 180 秒目录缓存 + BFS 边扫边搜（同时命中文件夹与视频）；与 Emby/Jellyfin/Plex/WebDAV 一样，所有主视频流转码与内封字幕提取均通过单会话随机 `X-Bridge-Token` 保护的内网桥接 `/api/v1/internal/sessions/{id}/raw` 向转码器提供无凭据流（其中 Samba 非 MP4 容器对内网桥接声明 `Accept-Ranges: none` 以避免 FFmpeg 尾部空读）。注：外挂非 VTT 字幕经 `extract_subtitle_vtt` 转换的残余凭据透传缺口（`GFR-002`）已归入 `ADR-0006` 待 Phase 8 `M0` 彻底关闭。

---

## 4. 目标架构演进（`Accepted` — `ADR-0006`，待 Phase 8 实现）

- **外挂字幕本地化转换与转码器网络隔离（`M0`）**：`serve_session_subtitle` 已拉取的外挂非 VTT 字幕改由共享临时文件转换，不再透传上游 URL/请求头至 FFmpeg。
- **双栈安全 DNS 重绑定防护与 Samba 预解析（`M1`）**：`build_safe_http_client` 注入自定义 `SafeDnsResolver`（云元数据严格 fail-all，双栈/mDNS 过滤 `fe80::` 避免误杀局域网 NAS）；`crates/samba` 在拉起 `smbclient` 前执行同规则 DNS 预解析并固定 `-I <ip>`。
- **Plex PIN 安全托管（`M1`）**：`POST/GET /api/v1/servers/plex/pin*` 统一返回脱敏 DTO，绝不向浏览器下发 `auth_token`；`AppState::pending_plex_pins` 绑定 `(pin_id, client_id)`，`POST /servers/test` 非破坏性 peek，`POST /servers` 认证落库成功后 consume。
