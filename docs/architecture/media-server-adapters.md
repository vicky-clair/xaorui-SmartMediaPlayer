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
- **局域网直连与防 SSRF / DNS 重绑定**：公共客户端工厂 `build_safe_http_client`（`crates/adapters/src/lib.rs`）注入自定义 `SafeDnsResolver`（云元数据严格 fail-all，生产环境拦截回环/内部敏感地址，双栈局域网过滤 `fe80::` 避免误杀 NAS），对每一跳重定向执行 SSRF 校验，并显式调用 `.no_proxy()` 防止宿主机 HTTP 代理误劫持局域网流量。

---

## 2. 统一零开销高级搜索与多源并发聚合

- **分词、高级语法与简繁互通**（`crates/adapters/src/lib.rs`）：
  - `split_search_tokens` 支持空格多词拆分，以及 **`-排除词`**（NOT 剔除）与 **`ext:<格式>`**（扩展名/封装匹配）。
  - 内置静态 $O(1)$ 繁简字折叠映射表（`fold_cjk_search_text`），实现零外部依赖、零硬件负担的**简繁中文互通**。
  - 针对仅支持单关键词查询的上游接口（Emby / Jellyfin / Plex），`primary_search_term` 自动跳过 `-` 与 `ext:` 词并按区分度权重（非 ASCII 权重 3 > 字母 2 > 数字 1）选取主词；`upstream_search_terms` 优先发简体归一化主词（若用户输入含繁体且上游返回空则自动回退原繁体词，日常简体/英文搜索零额外请求）；当 `search_requires_client_filter` 为真时执行分批拉取（最多 5 批 × 200 条 = 1,000 条）并在内存完成精确过滤与分页。
- **多服务器并发与独立超时**（`crates/server/src/routes.rs`）：
  - `/api/v1/libraries` 与 `/api/v1/media` 使用 `tokio::task::JoinSet` 并发请求多台服务器，并设置单源独立超时（媒体库 15s、列表 20s、搜索 30s），Emby / Jellyfin 适配器 HTTP 超时放宽至 45s；列表查询仅拉取轻量字段（移除 `MediaSources`/`Overview`/`Genres` 大表关联），并在超时/断连时通过 `format_upstream_http_error` 返回脱敏中文友好提示。
  - 条目详情（120s TTL）与硬件报告（30s TTL）采用内存缓存，变更/刷新时即时失效。

---

## 3. 各适配器技术要点

### Emby 适配器（`crates/emby`）
- 支持账号密码（`POST /emby/Users/AuthenticateByName`）与 API Key（`X-Emby-Token`），对上游路径段 ID 执行严格白名单校验。
- 支持**文件夹原貌视图**（`folder_mode=true` 时传 `Recursive=false` 且不限 `IncludeItemTypes`，完整返回子目录与未刮削视频）；搜索时启用 `Recursive=true` 且包含 `Movie,Series,Video,Episode,Folder`。
- 支持元数据编辑、授权删除、扫库触发、播放开始/进度/停止同步与无凭据流/字幕/海报代理。

### Jellyfin 适配器（`crates/jellyfin`，ADR-0002）
- 使用 `Authorization: MediaBrowser ...` + `X-MediaBrowser-Token`，兼容 Jellyfin 10.8–10.10+。
- **大库专项优化（8.5 万+ 条目实测）**：
  - 内置 `Semaphore(2)` 并发控制与 60 秒媒体库列表缓存，防止并发查询拖垮群晖等低功耗 NAS 的 SQLite；
  - 非文件夹模式递归平铺列表免全表 `COUNT(*)`（`EnableTotalRecordCount=false` + `limit + 1` 探针，并规避 Jellyfin 10.10.x 在 `EnableTotalRecordCount=false` 下仍返回本页条数的行为），支持任意页码直达翻页；
  - 支持 `folder_mode` 文件夹原貌视图、高级搜索、元数据编辑/删除、扫库与播放进度同步。

### Plex 适配器（`crates/plex`）
- 持久化稳定 `X-Plex-Client-Identifier`，支持现代 **Plex PIN OAuth**（`https://plex.tv/api/v2/pins`，令牌完全由后端 `AppState::pending_plex_pins` 按 `(pin_id, client_id)` 托管，不向浏览器泄露 `auth_token`）及局域网 `X-Plex-Token` 接入。
- 支持媒体库浏览、文件夹原貌模式（`/library/sections/{lib}/folder`）、高级多词搜索、时间线进度回传（`/:/timeline`）、元数据编辑与删除。

### WebDAV 适配器（`crates/webdav`，ADR-0003）
- 纯 Rust `reqwest` 实现（`PROPFIND` Depth:1、`MOVE`、`DELETE`、`GET`），支持 Basic Auth 与匿名访问。
- 60 秒目录列表缓存（刷新/改名/删除立即失效）；搜索时采用 **BFS 边扫边搜**（深度 4、8 并发目录、同时命中文件夹与视频文件，支持 `-排除词`、`ext:` 与简繁互通）。
- 自动发现同目录外挂字幕（`.vtt`/`.srt`/`.ass`/`.ssa`/`.sub`），支持 HTTP 206 Byte-Range 直通，主视频流转码统一经内网 `X-Bridge-Token` 桥接拉流。

### Samba (SMB2/SMB3) 适配器（`crates/samba`，ADR-0003）
- 在非 root 容器内通过 Debian `smbclient` 实现无特权访问（无需 `CAP_SYS_ADMIN` 挂载）。
- 严格校验 `smb://主机[:端口]/共享名[/子目录]` 并执行与 HTTP 适配器同规则的 DNS 预解析固定 `-I <ip>`；凭据仅写入原子 `0600` 进程级临时文件并在 Drop 时自动销毁；所有子进程启用 `.kill_on_drop(true)` 与显式超时。
- **防命令注入与精确解析**：
  - `list_dir` 与 `open_file_stream` 统一使用原生 `-D <目录>` 参数定位工作目录，强拒 `;` 分号注入与删除通配符 `*`/`?`；
  - `parse_smb_ls_output` 从行尾精确剥离 7 个空白分隔字段（属性、大小与 5 段 ctime 日期），避免目录大小为 `0` 时误匹配时间戳中的 `0` 导致目录名粘连。
- 180 秒目录缓存 + BFS 边扫边搜；主视频流转码与外挂字幕转换均实现**零上游凭据进入 FFmpeg**（外挂非 VTT 字幕由网关拉取到共享临时目录后交由转码器转换，Samba 非 MP4 容器对内网桥接声明 `Accept-Ranges: none` 避免 FFmpeg 尾部空读）。

---

## 4. 已落地安全强化基线（`ADR-0006` / `v0.2.0`）

- **外挂字幕本地化转换与转码器网络隔离**：`serve_session_subtitle` 已拉取的外挂非 VTT 字幕通过共享临时文件转换，彻底杜绝上游 URL/凭据进入 FFmpeg `argv`。
- **双栈安全 DNS 重绑定防护与 Samba 预解析**：HTTP 客户端与 Samba 适配器统一通过 `filter_resolved_addrs` 拦截云元数据与非授权回环地址。
- **Plex PIN 后端托管**：`POST/GET /api/v1/servers/plex/pin*` 统一返回脱敏状态 DTO，测试连接非破坏性 peek，保存落库成功后 consume。
