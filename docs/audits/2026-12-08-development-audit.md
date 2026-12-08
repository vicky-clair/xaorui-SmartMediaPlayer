# SmartMediaPlayer 全生命周期开发审计报告

| 项目 | 内容 |
|---|---|
| **审计对象** | SmartMediaPlayer（自托管局域网 Web 媒体播放器） |
| **代码版本** | Git `main` @ `6580ec7`（与 `origin/main` 一致，工作区无未提交改动） |
| **部署环境** | `192.168.9.165` — Debian GNU/Linux 13 (trixie)，4 vCPU / 7.5 GiB，Intel `/dev/dri/renderD128`，Docker Compose |
| **审计方式** | ①本地静态代码审计（只读） ②本地构建与测试实测 ③远端实机只读验证 ④专项并行审计交叉复核 |
| **审计边界** | 全程**未修改**本地或远端任何原有代码与数据；测试会话/转码作业均在验证后主动清理，实测残留 `ffmpeg_count=0`、缓存目录归零；远端 DB 业务行数与审计前一致（`media_servers=3`、`playback_history=37`） |
| **审计日期** | 2026-12-08 |

---

## 一、执行摘要

### 1.1 总体评价

SmartMediaPlayer 是一个**架构设计水平明显高于一般自托管项目**的作品。三级播放策略、FFmpeg 结构化参数构造、硬件能力单帧实测、凭据加密落库、路径沙箱、厂商适配器隔离等核心机制都**真实落地**而非纸面设计，本地 34 项测试**全部通过**，远端实机的 Direct Play 与 VAAPI 转码链路**端到端跑通**。

但作为一次完整的开发过程审计，必须指出三项系统性问题：

1. **开发节奏极端压缩**：全部 26,542 行初始代码在 `2026-12-06` 一天内落地，随后 12 个提交在 24 小时内完成 6 轮功能叠加。缺乏迭代沉淀，缺陷密度与回归风险显著高于同等功能量的常规项目。
2. **应用层完全缺少身份认证**：`/api/v1/*` 全部 36 个端点无任何鉴权中间件，且 CORS 为 `allow_origin(Any)`。这使得"谁能访问 18085 端口，谁就能删除媒体文件、写入服务器凭据、改写全局设置"——这是本次审计最高优先级的风险。
3. **文档宣称与实现存在系统性偏差**：兼容性矩阵标注的多个 "PASS" 项，在实机复核中暴露出**静默失效**（字幕烧录）与**能力边界未兑现**（硬件加速可观测性、决策维度缺失）等问题。

### 1.2 风险矩阵总览

| 严重级别 | 数量 | 核心代表问题 |
|---|---|---|
| **Critical** | 0 | — |
| **High** | 6 | API 无鉴权 + CORS 全开；SSRF IPv4-mapped IPv6 绕过；字幕烧录静默失效；FFmpeg argv 明文令牌；转码作业归属校验被绕过；并发上限 TOCTOU |
| **Medium** | 12 | 决策维度缺失；HEVC 位深门控只对 H.264 生效；客户端能力画像不可信；Plex 令牌下发浏览器；限流覆盖面极窄；主密钥降级语义；OpenAPI 4 处签名不符且无 schemas；前端零测试/无错误边界/无请求取消；stderr 未脱敏 |
| **Low / Info** | 15+ | 非常量时间比较、Range 后缀语义不一致、目录列举无上限、许可清单缺项、无 CI、无 `rust-toolchain.toml` |

> **风险定级说明**：本次审计未发现 Critical 级（可导致远程代码执行或无需前置条件的系统接管）问题。最高级别定为 High，反映"局域网内任一主机可造成不可逆数据损失"这一实际影响面。

### 1.3 实机验证结果汇总（关键 10 项）

| # | 验证项 | 实测结果 | 判定 |
|---|---|---|---|
| 1 | 健康检查 `/api/v1/health` | `{"database":true,"status":"ok","transcoder":true}` | ✅ 通过 |
| 2 | 转码器 8081 宿主机可达性 | `HTTP:000`（不可达），仅 `expose` 未发布 | ✅ 符合基线 |
| 3 | transcoder 无/错 token 鉴权 | 均返回 `401 UNAUTHORIZED` | ✅ 通过 |
| 4 | 内部桥接端点无 token | `401`；常量时间比较 | ✅ 通过 |
| 5 | 凭据落库形态 | `v1:` 前缀 AES-256-GCM 密文（83/139 字节），无明文 | ✅ 通过 |
| 6 | 主密钥文件权限 | `secret.key` 64 字节，权限 `600` | ✅ 通过 |
| 7 | VAAPI 硬件实测 | `h264_vaapi` 单帧探测成功，`verified:true`；QSV 探测失败且如实标记 `verified:false` | ✅ 通过（无静默造假） |
| 8 | Direct Play 全链路 | 会话 201 → 决策 `direct_play` → 流代理返回 `206 Partial Content` + `content-range: bytes 0-1023/508473187`，MP4 `ftyp` 头正确 | ✅ 通过 |
| 9 | VAAPI 转码全链路 | FFmpeg 实参含 `h264_vaapi` + `scale_vaapi`，HLS 分片 `seg_%05d.ts` 正常产出，`fallback_used=false`，作业进度 26.14% | ✅ 通过 |
| 10 | **字幕烧录链路** | API 返回 `subtitle_mode:"burn_in"`，但 FFmpeg 实参为 `-sn`（丢弃字幕）且无烧录滤镜 → **静默失效** | ❌ **失败** |

---

## 二、开发过程审计

### 2.1 演进时间线

```text
2026-12-06 04:58  初始提交 f2ae92c —— 26,542 行一次性落地
                  ├─ 12 个 crate + React SPA + 双容器部署
                  ├─ Emby / Jellyfin / Plex 三适配器
                  └─ VAAPI + 文件管理 + 主题 + i18n + 影院播放界面

2026-12-06 05:48  5b092f4  WebDAV + Samba 适配器（+3,916 行）
2026-12-06 09:xx  e2fb586  并发查询 / SMB缓存 / 全 VAAPI 硬解
2026-12-06 10:xx  6c59bfe  拖拽定位 / HLS跳转 / 字幕完整显示
2026-12-06 12:xx  7218df2  工坊上传渲染（+1,403 行）
2026-12-06 14:xx  e8b2de1  多源搜索修复（+1,374 行）
2026-12-06 16:xx  49ae230  Shaka 3015 竞态修复
2026-12-07 06:00  f2651e5  格式化 + 文档重写（+1,295 行）
2026-12-07 07:00  455cfb9  m3u8 就绪轮询 + FLV seek 重试
2026-12-07 09:00  8d08615  暂停心跳保活
2026-12-07 11:00  6580ec7  非MP4兼容 / VAAPI 路由 / Samba 启动提速
```

**审计发现**：13 个提交、两天、单一作者、零分支、零 tag、零 CI。提交信息质量较高（符合 Conventional Commits 风格，能准确反映意图），但这种"高速迭代 + 事后补文档"的模式存在明显代价：

- **无版本标记**：`git tag` 为空，无法建立发布基线，回滚缺少锚点。
- **无 CI**：README 声明了 `cargo fmt/clippy/test` 与 `npm run lint/tsc/build` 六条校验命令，但**仓库中无任何 CI 配置**，所有校验依赖人工执行。这是 34 项测试停留在"手写单测"层面、无回归护栏的根本原因。
- **测试与实现的比例失衡**：2.8 万行代码对应 34 个测试函数（约 1:820）。`crates/transcoder/src/manager.rs`（1,158 行，承载并发/取消/超时/回退/清扫全部核心逻辑）仅 2 个测试，且均为路径净化类——**作业生命周期零覆盖**。

### 2.2 需求范围失控风险

AGENTS.md §2 明确将"替换媒体服务器""重建媒体库""修改原始媒体文件"列为非目标。但开发过程中新增了 **Jellyfin、WebDAV、Samba(SMB2/3) 三类适配器**、**双模式文件管理（含宿主机目录写入/删除）**、**影院工坊（上传渲染导出）** 三大块能力，均以 ADR-0002/0003/0004 记录为"用户明确要求"。

**评价**：ADR 流程执行规范（4 份 ADR 均含 Context/Decision/Trade-offs），架构演进可追溯，这是值得肯定的。但须指出：写入宿主机文件系统、删除原始媒体、200MB 上传渲染等能力**超出了"媒体播放器"的产品边界**，且这些能力恰恰是本次审计中安全风险最集中的区域（R-01 无鉴权 + 文件删除端点）。**范围扩张与安全控制薄弱的耦合是本项目最值得管理层关注的问题。**

---

## 三、安全审计

### 3.1 已正确实现的安全控制（客观记录）

以下控制经**代码审计 + 远端实机双向验证**确认有效：

| # | 控制项 | 证据 |
|---|---|---|
| 1 | 凭据 AES-256-GCM 加密落库，密文带 `v1:` 版本前缀 | `crates/storage/src/lib.rs:83,159`；`crates/core/src/security.rs:31-43`；**实机 DB 读取确认密文形态** |
| 2 | 转码控制端口不发布到宿主机 | `docker-compose.yml:48-49`（仅 `expose:`）；**实机 `curl 127.0.0.1:8081` 返回 HTTP:000** |
| 3 | 内部桥接鉴权 + 常量时间比较 | `routes.rs:1503-1507`；**实机无 token → 401** |
| 4 | transcoder 侧鉴权 fail-closed | `crates/transcoder/src/api.rs:60-64`；**实机无/错 token → 401** |
| 5 | 路径沙箱：canonicalize 后前缀校验，拦截符号链接逃逸 | `crates/server/src/file_manager.rs:232-250` |
| 6 | 根目录删除/改名/移动三重锁 | `file_manager.rs:497-503,562-570,635-643` |
| 7 | 无 Shell 拼接，FFmpeg/smbclient/fframes 全结构化参数数组 | `ffmpeg_args.rs:60-67`、`samba/src/lib.rs:211-213`；**实机 `/proc/<pid>/cmdline` 确认为参数数组** |
| 8 | SMB 口令不进 argv，走 0600 临时文件 | `samba/src/lib.rs:157-180` |
| 9 | HTTP 客户端逐跳校验重定向 + `.no_proxy()` | `crates/adapters/src/lib.rs:439-460` |
| 10 | 上传限制在流式读取中即生效，不先落盘 | `routes.rs:106`、`1958-1969` |
| 11 | 浏览器不接触上游凭据，只拿会话路径 | `routes.rs:958-966`、`state.rs:26-33`；**实机返回 `playback_url` 为应用自身路径** |
| 12 | 容器非 root + `no-new-privileges` + 不挂 Docker socket + 独立内网 | **实机 `docker inspect` 确认 `User=997:984`、`Privileged=false`、`CapAdd=null`** |
| 13 | 硬件能力实测而非纸面推断，未验证设备不被推荐 | `crates/hardware/src/lib.rs:253-289`；**实机 QSV `verified:false` 被如实标记** |
| 14 | 主密钥文件 0600 权限 | **实机 `stat` 确认 `600`、64 字节** |
| 15 | 错误响应统一 `{code, message}`，不直接暴露厂商原始错误 | `crates/core/src/error.rs:41-79` |
| 16 | 转码资源服务端强制钳制（高度/码率/并发/超时） | `manager.rs:193-199,558,583-590`；**实机 `max_height=1080`、`bitrate=12000` 生效** |

### 3.2 High 级问题

#### H-01　应用层零身份认证 + CORS 全开（最高优先级）

**证据**：`crates/server/src/routes.rs:118-126`
```rust
let mut router = Router::new()
    .nest("/api/v1", api)
    .with_state(state)
    .layer(CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any))
    .layer(TraceLayer::new_for_http());
```

**实机验证**：
```
$ curl -X DELETE http://127.0.0.1:18085/api/v1/servers/<不存在的UUID>
HTTP:404                                  ← 非 401，说明已进入业务处理
$ curl -X OPTIONS -H 'Origin: https://evil.example.com' \
       -H 'Access-Control-Request-Method: DELETE' .../api/v1/files/entry
HTTP/1.1 200 OK
access-control-allow-origin: *
access-control-allow-methods: *
access-control-allow-headers: *
```

**影响**：任意可达 18085 的主机可：删除媒体文件（`DELETE /files/entry`）、改名/移动/新建目录、写入攻击者控制的媒体服务器配置、篡改全局设置、上传 200MB 文件、取消他人转码作业。叠加 CORS `Any` 后，**受害者浏览器访问任意恶意网页即可跨源完成上述操作**（预检被放行）。

**违反**：AGENTS.md §13「对管理功能使用适当认证」。

**建议**：引入管理会话中间件覆盖全部 `/api/v1`；CORS 改为显式 origin 白名单；若确定采用"纯局域网可信模式"，应通过 ADR 正式声明并同步收敛 CORS。

#### H-02　SSRF 过滤被 IPv4-mapped IPv6 绕过（已实机证实）

**证据**：`crates/core/src/security.rs:122-128`
```rust
IpAddr::V6(v6) => {
    let segs = v6.segments();
    (segs[0] & 0xffc0) == 0xfe80
        || v6.is_unspecified()
        || (segs[0] == 0xfd00 && segs[1] == 0x0ec2)
}
```
未对 IPv4-mapped 地址做 `to_ipv4()` 归一化。

**实机验证（决定性证据）**：
```
$ curl -X POST .../api/v1/servers/test \
    -d '{"server_type":"emby","base_url":"http://[::ffff:169.254.169.254]/latest/meta-data","api_key":"x"}'
{"code":"UPSTREAM_ERROR","message":"...error sending request for url
 (http://[::ffff:a9fe:a9fe]/latest/meta-data/emby/System/Info/Public)"}
HTTP:502                                ← 请求已实际发出，校验被绕过

$ ... base_url:"http://2852039166/latest/meta-data"   # 十进制 IP
{"code":"SECURITY_VIOLATION","message":"...metadata IP addresses are blocked"}
HTTP:400                                ← 十进制 IP 被正确拦截
```
对照实验证明：同一攻击意图下，仅因 IP 表示法不同，一个被放行、一个被拦截。

**影响**：云环境（AWS/GCP/阿里云元数据服务 `169.254.169.254`）中可被读取实例凭据；内网其他私有 IP（`127.0.0.0/8`、`::1`、RFC1918）亦在允许范围。

**建议**：`V6` 分支先做 `to_ipv4_mapped()` 归一化；增加 DNS 解析后 IP 复核并固定连接 IP（防 DNS 重绑定）。

#### H-03　字幕烧录链路静默失效（实机发现，比静态审计更严重）

**现象**：请求烧录字幕时，API 返回 `"subtitle_mode":"burn_in"`，但 FFmpeg 实际命令中**既无烧录滤镜、也无字幕映射**，仅有 `-sn`（显式丢弃字幕）。

**实机证据**：
```
API 响应：
"decision":{"method":"transcode","subtitle_mode":"burn_in",
            "selected_subtitle_stream_index":2,"acceleration":"vaapi"}

实际 FFmpeg argv：
-map 0:v:0 -map 0:a:0? -vf scale=-2:'min(ih,1080)',format=nv12,hwupload
-c:v h264_vaapi ... -sn -f hls ...
            ↑ 无 -filter_complex，无字幕流映射
```

**根因链（已定位到具体行）**：
1. `routes.rs:1072-1078` 计算内嵌字幕相对序号时**过滤了外挂字幕**：
   ```rust
   let embedded_subtitle_ordinal = decision.selected_subtitle_stream_index
       .and_then(|sel_idx| source.subtitle_streams.iter()
           .filter(|s| !s.is_external)      // ← 外挂字幕在此被丢弃
           .position(|s| s.index == sel_idx)
           .map(|pos| pos as i32));        // ← 结果 None
   ```
2. `routes.rs:1094` 仍传入 `burn_in_subtitle: decision.subtitle_mode == SubtitleMode::BurnIn` → **true**
3. `ffmpeg_args.rs:70-72`：`burn_image_sub = is_transcode && burn_in_subtitle && subtitle_stream_index.is_some()` → 因索引为 `None` → **false**
4. 走非烧录分支 → 叠加 `ffmpeg_args.rs:367` 的 `-sn` → 字幕被彻底丢弃

**实机 DB 佐证**：`target` 字段确为 `{"subtitle_stream_index": null, "burn_in_subtitle": true}`。

**影响**：用户开启字幕烧录后**既得不到烧录字幕，也得不到外挂字幕**（无任何错误提示、无失败告警）。这直接使 `docs/compatibility/playback-matrix.md` 中「MP4/MKV（图形字幕）→ overlay 字幕烧录」一行失去依据。

**附加发现（本地像素级实测）**：即便修复序号问题，当前 `overlay` 滤镜链的语义仍需复核——FFmpeg `overlay` 滤镜规格为 `VV->V`（双视频输入），而实现传入的是字幕流 `[0:s:N]`。本地以 `ffmpeg 4.2.3` 实测：命令退出码为 0、滤镜图接受输入，但**逐像素比对渲染帧与对照帧差异为 0**——即字幕并未真正烧录。部署环境 `ffmpeg 5.1.9` 的 `-filters` 输出显示**无 `graphicsub2text`**，但**有 `ass` / `subtitles`（libass，buildconf 已确认 `--enable-libass`）**。正确修复方向应为 libass `subtitles=` / `ass=` 滤镜，或先将图形字幕经 `graphicsub2text` 转码后再 overlay。

#### H-04　上游凭据明文进入 FFmpeg 进程 argv

**实机证据**（`/proc/<pid>/cmdline` 直接读取）：
```
ffmpeg ... -headers X-Emby-Token: 127e1a3d6a5842668523367e08bfaf2c
  X-Emby-Authorization: MediaBrowser Client="SmartMediaPlayer", ...,
  Token="127e1a3d6a5842668523367e08bfaf2c" ...
```

**影响**：容器内任意进程（同 UID 或 root）读取 `/proc/*/cmdline` 即可获得 Emby 令牌；令牌亦会进入 `ps`、`top`、审计日志与崩溃转储。项目在 Samba 适配器上**已正确使用 `-A` 临时凭据文件规避 argv 暴露**（`samba/src/lib.rs:157-180`），但转码链路未沿用该做法。

**建议**：改用 `-headers` 文件输入（`-headers `<文件>``）或 stdin 传入；或为该头单独走鉴权代理。

#### H-05　转码作业归属校验被 HTTP 路由绕过

**证据**：`routes.rs:1821-1823` 调用 `cancel_job(job_id, None)`，而 `manager.rs:603-611` 的归属校验**仅在 `session_id` 为 `Some` 时生效**：
```rust
if let Some(sid) = session_id {
    if rec.job.session_id != sid {
        return Err(AppError::Forbidden(...));
    }
}
```
停止会话路径（`routes.rs:1311-1314`）正确传入了 `session_id`，但独立的取消端点未传。

**违反**：AGENTS.md §11「防止一个用户的作业取消另一个用户的作业」。

**影响**：`GET /api/v1/transcodes`（无鉴权）可获取 job_id，进而取消他人作业（FFmpeg 被 kill、分片目录被删）。

#### H-06　转码并发上限 TOCTOU 非原子

**证据**：`crates/transcoder/src/manager.rs:200-220`（`read()` 锁内计数）与 `:257-266`（`write()` 锁内登记）分离，中间无占位。并发请求可同时通过检查。

**影响**：实际 FFmpeg 进程数可超过 `max_concurrent_jobs`（默认 2），核显/CPU/内存超限。与 H-01（无鉴权）叠加后可被主动触发。

### 3.3 Medium 级问题（择要）

| 编号 | 问题 | 证据 |
|---|---|---|
| M-01 | **决策引擎维度缺失**：AGENTS.md §8.4 要求 9 个维度，实际仅覆盖约 5 个。`is_hdr`、`frame_rate` 在整个决策引擎中从未被读取；`supports_hdr` 为死枚举 | `crates/playback/src/lib.rs:339-405`；`crates/core/src/models.rs:365` |
| M-02 | **HEVC 位深门控缺失**：Profile/色深门控仅在 `video_codec == "h264"` 分支，HEVC Main10 / 4:2:2、AV1 10bit 仅凭编码名判定可直解 | `crates/playback/src/lib.rs:76-105` |
| M-03 | **客户端能力画像不可信**：`capabilities` 取自未鉴权请求体且后端零校验，可伪造强制 Direct Play（黑屏）或强制 Transcode（资源消耗） | `routes.rs:963-968` |
| M-04 | **Plex 长效令牌下发浏览器**：PIN 接口返回 `auth_token` 字段给前端，前端再回传 | `crates/plex/src/lib.rs:27-33`；`routes.rs:350-372`；`api.ts:98-107`。**实机确认响应含 `"auth_token"` 字段** |
| M-05 | **限流覆盖面极窄**：仅 `/servers/test` 与 `/servers` 共用一个全局 20 次/60 秒桶；文件删除、上传、渲染、取消任务无限流 | `crates/server/src/state.rs:124` |
| M-06 | **主密钥降级语义危险**：`SMP_MASTER_KEY` 为空时生成 `config/secret.key`，密钥丢失后重建 → 全部凭据不可解密，日志无法区分首次生成与丢失重建；且先写后 chmod 存在 umask 权限窗口 | `crates/server/src/main.rs:71-99`。**实机确认 `SMP_MASTER_KEY=` 为空** |
| M-07 | **OpenAPI 与实现 4 处签名不符 + 全文无 `components/schemas`**，规范不可用于生成客户端 | `docs/api/openapi.yaml:291,297,395,401` vs `routes.rs:89,93,113` |
| M-08 | **前端零测试框架**（无 vitest/jest，测试文件数 0）、无 ErrorBoundary、无 AbortController（请求竞态） | `apps/web/package.json:6-11`；全仓 `*.test.*` = 0 |
| M-09 | **stderr 未脱敏写入 `error_details`** 并经 `/api/v1/transcodes` 回传，可能含带凭据 URL | `manager.rs:544-560`、`297-302` |
| M-10 | **FFmpeg 重定向不受 SSRF 策略约束**：`validate_server_url` 仅校验初始 URL，后续 30x 由 FFmpeg 自行跟随 | `manager.rs:190`、`718` |
| M-11 | **内部 token 缺省为公开常量**：compose `change-me-in-env-file` / 代码 `smp-dev-internal-token`，启动仅 `warn!` 不拒绝 | `docker-compose.yml:17`；`main.rs:32-35` |
| M-12 | **播放会话无 TTL、无容量上限**，浏览器崩溃后凭据类数据驻留内存 | `routes.rs:1036`、`1151` |

### 3.4 实机观察到的运维级问题（非代码缺陷，但影响交付质量）

- **Jellyfin 适配器持续超时**：`docker logs` 中 `bdf4a9c9`（群晖jellyfin）反复出现 `Timed out fetching libraries` / `Timed out querying items`。**复核时该服务器 `HTTP:200, time:0.10s` 正常可达**——属间歇性慢响应而非不可达，说明超时阈值（10s）偏紧或聚合查询在并发下被拖慢。
- **转码作业取消率异常高**：历史 64 个作业中 **49 个为 `cancelled`**（28 个 accel=none、21 个 vaapi），仅 12 个 completed。需结合前端行为判断是"用户频繁切流"还是"作业被过早取消"，当前无埋点可区分。
- **工坊缓存持续增长**：`/app/cache/transcode/fframes` 达 **77MB**，仅有 `fframes/` 与 `subtitles/` 两个目录，无独立清理策略。

---

## 四、播放与转码管线审计

### 4.1 实机跑通的完整链路（正面记录）

**Direct Play**：
```
POST /api/v1/playback/sessions  →  HTTP 201
{"decision":{"method":"direct_play","reason":"client_compatible_direct_play",
  "explanation":"Direct Play: browser supports container 'mp4', video 'h264', and audio 'aac'."},
 "stream_type":"native","playback_url":"/api/v1/playback/sessions/<id>/stream"}

GET .../stream (Range: bytes=0-1023)  →  HTTP 206
content-range: bytes 0-1023/508473187
body: 00 00 00 20 66 74 79 70 71 74   ← 合法 MP4 ftyp 头
```

**VAAPI 转码**：
```
决策：method=transcode, reason=video_codec_unsupported, acceleration=vaapi
FFmpeg 实参（/proc 读取）：
  -vaapi_device /dev/dri/renderD128
  -vf scale=-2:'min(ih,1080)',format=nv12,hwupload
  -c:v h264_vaapi -rc_mode CQP -qp 21
  -c:a aac -ac 2 -ar 48000 -af aresample=async=1:first_pts=0
  -f hls -hls_time 2 -hls_flags independent_segments -hls_segment_type mpegts
产物：index.m3u8 + seg_00000.ts…seg_00005.ts（85-96KB/片）
作业：status=running, accel=vaapi, fallback_used=false, progress=26.14%
```

**结论**：决策引擎 → 转码下发 → 硬件编码 → HLS 切片 → 应用代理 → 浏览器，**主干链路完整可用**。硬件加速声明与实际命令一致（不存在"声明 vaapi 但命令无 vaapi 参数"的路径）。

### 4.2 发现的问题

| 编号 | 级别 | 问题 | 证据 |
|---|---|---|---|
| H-03 | High | 字幕烧录静默失效（详见 3.2） | 实机 + `routes.rs:1072-1078` |
| H-06 | High | 并发上限 TOCTOU | `manager.rs:200-220` |
| M-02 | Medium | HEVC Main10 未被 Profile/位深门控拦截 | `playback/src/lib.rs:76-105` |
| M-03 | Medium | 客户端能力画像零校验 | `routes.rs:963-968` |
| M-09 | Medium | FFmpeg stderr 未脱敏入库并回传 | `manager.rs:544-560` |
| M-13 | Medium | 音轨相对序号假定"适配器数组顺序 == 容器内流顺序"，配合 `-map 0:a:N?` 的 `?` 语义，序号错位时**静默丢音轨** | `ffmpeg_args.rs:161-168`、`routes.rs:1059-1076` |
| M-14 | Medium | 硬件加速不可区分"全链路 VAAPI"与"混合 VAAPI"：两者均为 `accel=vaapi, fallback_used=false`，API 层面无法证伪 | `manager.rs:317-345`；`models.rs` 无 `decode_mode` 字段 |
| M-15 | Medium | 会话响应中的 `acceleration` 是"意图"而非"实际"（FFmpeg 尚未产出、回退未发生） | `routes.rs:1102-1104` |
| M-16 | Medium | 作业超时按**每次尝试**计时，最多 3 次尝试 → 总时长上界 ≈ 3×7200s，与配置语义不符 | `manager.rs:558-600` |
| M-17 | Medium | 取消后固定 `sleep(400ms)` 即删目录，未等待子进程确认退出 | `manager.rs:627-631` |
| M-18 | Medium | 前端 `MediaCapabilities` 结果可**覆盖** `canPlayType` 的否定结论（Chromium 下 `canPlayType('hvc1')==''` 正是"无 HEVC 解码"信号） | `apps/web/src/lib/capabilities.ts:46-60` |
| M-19 | Low | `Queued` 状态定义存在但无任何代码路径写入 | `manager.rs:205-211` |
| M-20 | Low | `use_fmp4` 在决策侧与参数侧独立计算，别名集合不一致 | `playback/src/lib.rs:401` vs `ffmpeg_args.rs:171-179` |

### 4.3 兼容性矩阵的文档与实现偏差

`docs/compatibility/playback-matrix.md` 共标注 16 项 PASS。逐项复核结论：

| 矩阵声明 | 复核结果 |
|---|---|
| MP4 H.264/AAC Direct Play | ✅ 实机验证通过（206 + ftyp） |
| MKV H.264 → Remux | ✅ 决策逻辑与实现一致 |
| MKV HEVC 无客户端支持 → Transcode VAAPI | ✅ 实机验证通过 |
| MKV HEVC 4K → Remux PASS | ⚠️ **存在缺口**：HEVC Main10 未被门控，4K 片源常见 Main10，该 PASS 不具普适性 |
| H.264 High 4:4:4 / 10-bit → Transcode | ✅ 门控生效（但仅 H.264） |
| 图形字幕 PGS → overlay 烧录 | ❌ **不成立**：烧录链路静默失效（H-03） |
| Samba SMB2/3 → Direct Play / Remux / Transcode | ✅ 桥接机制成立；SMB 认证在本次匿名探测下失败（预期，需凭据） |
| 影院工坊上传渲染 | ✅ 机制存在（产物目录 77MB） |

> **矩阵文档的标注纪律总体良好**（WebM/AV1 明确标"待实测"），但"PGS 烧录"一行在实现存在实质缺陷的情况下仍列入矩阵，需修正。

---

## 五、架构与适配器审计

### 5.1 厂商隔离：成立（重要正面结论）

| 检查项 | 结果 |
|---|---|
| 前端出现 Emby/Jellyfin/Plex 专有 API 路径 | **0 处**（`/Users/AuthenticateByName`、`PROPFIND`、`X-Emby-Token`、`MediaBrowser`、`smb://` 均无命中） |
| 厂商原始 JSON 泄漏到前端 | **未发现**：5 个适配器各自持有私有 DTO，经映射函数转为统一 `MediaItem`/`MediaSource` |
| 敏感字段外泄防护 | `direct_stream_path`、`external_path` 使用 `#[serde(skip_serializing)]` 阻止序列化（`models.rs:178,252`） |
| 适配器契约一致性 | trait 共 17 方法，**5 个适配器全部 17/17 覆写**，无 `cfg` 绕过、无空实现 |
| 统一领域模型完整性 | AGENTS.md §6 要求的 **16 个概念全部存在**，无缺失 |

**评价**：这是本项目**架构执行质量最高的部分**，完全达成 AGENTS.md §3.2「前端不得直接实现厂商专有逻辑」的要求。

### 5.2 发现的问题

| 编号 | 级别 | 问题 | 证据 |
|---|---|---|---|
| M-04 | Medium | Plex PIN 长效令牌下发浏览器（**实机确认响应含 `auth_token`**） | `plex/src/lib.rs:27-33` |
| M-21 | Medium | WebDAV/Samba/Plex 无条件返回 `is_admin: true`，伪造管理员语义（违反 §7「不得伪造共同行为」） | `webdav/src/lib.rs:427-431`、`samba/src/lib.rs:539-543`、`plex/src/lib.rs:613-618` |
| M-22 | Medium | `AdapterCapabilities` 仅 9 个通用布尔位，无厂商专属能力维度，前端只能靠 `server_type` 分支判断 | `crates/adapters/src/lib.rs` |
| M-23 | Medium | 大量 `AppError::Upstream(format!(...{e}))`（约 98 处）将 reqwest 原始错误文本回传前端，违反 §16 | `routes.rs:1549-1551` 等 |
| M-24 | Low | trait 提供默认实现（返回 `BadRequest`），适配器"忘记实现"不会暴露 | `adapters/src/lib.rs:224-231` |
| M-25 | Low | `docs/THIRD-PARTY-LICENSES.md` 未列 `clsx`、`tailwind-merge` 等实际生产依赖 | `package.json:14,17` |
| M-26 | Low | 无 `rust-toolchain.toml`，本地工具链未固定（Dockerfile 内固定 1.90.0） | `docker/app.Dockerfile:23` |

### 5.3 前端工程成熟度

| 维度 | 现状 | 评级 |
|---|---|---|
| TypeScript 严格度 | `strict: true`，**实际 `any` 0 处**，`@ts-ignore` 0 处 | 优 |
| 类型与后端一致性 | `types.ts` 与 `models.rs` 逐字段对应，无厂商私有字段 | 优 |
| i18n 覆盖 | zh/en/ja 三语结构完整；残留未国际化仅 5 处（`api.ts` 4 处、`StudioPanel.tsx:340` 1 处） | 良 |
| 主题健壮性 | 6 主题 CSS 变量齐备，localStorage 带白名单校验 | 良 |
| Shaka 生命周期管理 | 串行化销毁 + `attachEpochRef` 世代令牌，防 Shaka 3015 竞态 | 良 |
| 事件监听清理 | 全部配对 remove，`createObjectURL` 0 处 | 良 |
| **错误边界** | **无 ErrorBoundary** | 差 |
| **请求取消** | **无 AbortController（0 处）、无请求世代守卫**，快速切库存在乱序覆盖竞态 | 差 |
| **测试** | **无框架、无测试文件（0）** | 差 |
| 组件体量 | VideoPlayer 2095 行 / App.tsx 1536 行 / FileManagerPanel 1215 行 | 差 |

---

## 六、文档与规范一致性

| 文档 | 状态 | 说明 |
|---|---|---|
| `docs/architecture/*.md`（5 份） | ✅ 齐备 | 结构完整，与实现大体相符 |
| `docs/adr/0001-0004` | ✅ 齐备 | 4 份 ADR 均含 Context/Decision/Trade-offs，架构演进可追溯 |
| `docs/api/openapi.yaml` | ⚠️ **部分不符** | 端点数量 36=36，但 4 处路径签名不符；**全文无 `components/schemas`**，响应体无 schema |
| `docs/compatibility/playback-matrix.md` | ⚠️ **部分不符** | 多数 PASS 属实；PGS 烧录行需修正；HEVC 4K PASS 存在适用范围缺口 |
| `docs/THIRD-PARTY-LICENSES.md` | ⚠️ 不完整 | 漏列若干前端生产依赖 |
| 必需文档清单（AGENTS.md §21） | ✅ **全部齐备** | 8 类文档无一缺失 |

---

## 七、测试与质量门禁

### 7.1 实测执行结果

**`cargo test --workspace --all-targets`（在独立 target 目录执行，未污染仓库）**：

```
smp_adapters     2 passed    smp_core       4 passed    smp_emby      1 passed
smp_hardware     2 passed    smp_jellyfin   1 passed    smp_playback  8 passed
smp_plex         1 passed    smp_samba      3 passed    smp_server    4 passed
smp_storage      1 passed    smp_transcoder 5 passed    smp_webdav    1 passed
integration_playback 1 passed
─────────────────────────────────────────────
合计 34 passed / 0 failed
```

**结论**：现有测试**全部通过**，无 flaky、无失败用例。

### 7.2 覆盖率缺口（对照 AGENTS.md §17）

| AGENTS.md 要求 | 现状 | 缺口 |
|---|---|---|
| 域模型转换 | ❌ **零测试** | `crates/core/src/models.rs` 无单测 |
| 播放决策规则 | ⚠️ 部分 | 8 个用例覆盖主干，但无 HDR/帧率/分辨率上限/音轨切换用例 |
| 编解码兼容性评估 | ⚠️ 部分 | 无 HEVC Main10 等非 H.264 Profile 用例 |
| 媒体服务器标识符处理 | ❌ 缺失 | — |
| 转码参数构造 | ⚠️ 部分 | 缺 QSV/NVENC/软编/烧录链断言；`-map` 相对序号无用例 |
| 配置校验 | ❌ 缺失 | — |
| 数据库迁移 | ⚠️ 部分 | 仅正向链路，无幂等/回滚用例 |
| 集成测试（Emby/Plex/Jellyfin 浏览器/会话/进度/转码创建/取消） | ❌ **严重不足** | 唯一集成测试**只覆盖 Direct Play**，Remux/Transcode/转码器交互/硬件回退/作业取消**全无集成覆盖** |

**关键结论**：`.md` 文档与 `AGENTS.md` 承诺的集成测试矩阵（Emby 连接、Plex 连接、库浏览、媒体项检索、播放会话准备、进度上报、转码任务创建、转码任务取消）**实际覆盖率约 12%**（仅"媒体项检索 + Direct Play 播放会话"两项）。

### 7.3 质量门禁缺失

- **无 CI**：仓库中无任何 CI 配置；README 声明的 6 条校验命令全靠人工。
- **无版本标签**：无法建立发布基线。
- **无 `rust-toolchain.toml`**：本地开发工具链未固定。

---

## 八、结论与整改建议

### 8.1 客观结论

SmartMediaPlayer **不是一个敷衍的项目**。它具备完整的三级播放架构、真实生效的硬件加速与软件回退、严格的凭据隔离、正确的厂商适配边界，并且主干链路在真实部署环境中**已被本次审计独立验证跑通**。其文档质量在自托管播放器项目中属于上乘。

但本次审计也确认了三类需要立即处理的问题：

1. **安全基线未完成**：应用层零鉴权 + CORS 全开，使项目自述的"局域网可信"前提在存在浏览器恶意网页的局域网环境中不成立。
2. **存在静默失效**：字幕烧录链路对外宣称成功、实际丢弃字幕；转码并发上限可被突破；硬件加速的实际模式不可观测——这些违反项目自身"绝不静默造假"的立身原则。
3. **文档与实现存在系统性偏差**：兼容性矩阵与 OpenAPI 均存在与实际不符的条目，且缺少 CI 与集成测试作为防回归机制。

### 8.2 整改优先级

**P0（立即，建议 1 周内）**
1. 为 `/api/v1/*` 增加身份认证中间件；CORS 改为显式 origin 白名单【H-01】
2. SSRF 过滤补 IPv4-mapped 归一化 + DNS 解析后 IP 复核【H-02】
3. 修复字幕烧录：外挂字幕序号传递 + 改用 libass `subtitles=` 滤镜，并补"烧录后字幕可见"的像素级断言【H-03】
4. FFmpeg 凭据移出 argv（改用 `-headers` 文件）【H-04】

**P1（两周内）**
5. 转码并发上限改为单写锁内"检查+登记"或 `Semaphore`【H-06】
6. 取消端点强制携带并校验 `session_id`【H-05】
7. Plex 令牌由后端持有，前端只传 `pin_id`【M-04】
8. 内部 token 缺省时拒绝启动【M-11】
9. 限流扩展至删除/上传/渲染/取消，并改为按 IP 独立桶【M-05】

**P2（一个月内）**
10. 决策引擎补齐 HDR/帧率/分辨率维度；Profile 门控泛化至 HEVC/AV1【M-01、M-02】
11. 服务端对客户端能力上报取保守交集【M-03】
12. `TranscodeJob` 增加 `decode_mode` 字段，区分全链路/混合/软解【M-14】
13. stderr 与上游错误统一脱敏后再入库/回传【M-09、M-23】
14. OpenAPI 补 `components/schemas` 并对齐 4 处路径差异【M-07】
15. 修正兼容性矩阵的 PGS 行与 HEVC 4K 行表述【4.3】

**P3（工程基建）**
16. 引入 CI：`fmt` + `clippy -D warnings` + `cargo test` + 前端 lint/tsc/build
17. 前端引入 Vitest，补 `api.ts` 错误映射与 VideoPlayer 生命周期用例；引入 ErrorBoundary 与请求世代守卫【M-08】
18. 补齐 AGENTS.md §17 要求的缺失单测（域模型、配置校验、标识符处理、烧录参数构造、Remux/Transcode 集成路径）
19. 增加 `rust-toolchain.toml` 与 Git 版本标签
20. 主密钥强制生产环境显式配置，DB 存密钥指纹以识别"丢失重建"【M-06】

### 8.3 架构决策建议

项目当前处于"功能丰富 + 安全门禁薄弱"的失衡状态。建议在下一阶段引入一份 **ADR-0005：局域网可信边界与访问控制模型**，明确：

- 是否采用"纯可信局域网"模式（则应收敛 CORS、禁用破坏性端点、加二次确认）；
- 或采用"可选口令/会话"模式（则应覆盖全部端点并默认开启）；
- 决策引擎的客户端能力信任模型（信任/折中/不信任三档）；
- 字幕烧录的依赖前置条件（要求 FFmpeg 构建含 libass 或 graphicsub2text，并在启动时探测）。

---

## 附录 A　审计方法与可复现性

### A.1 审计手段

| 手段 | 说明 |
|---|---|
| 静态代码审计 | 全量阅读 12 个 crate 核心文件 + 14 份文档；每条结论均带 `文件:行号` |
| 专项并行审计 | 三个独立审计域（安全/播放转码/适配器前端），结论交叉复核；**其中 1 条子审计论断经实机验证后被修正**（H-03 的性质与根因） |
| 本地构建测试 | `cargo test --workspace --all-targets`，`CARGO_TARGET_DIR` 指向系统临时目录，**不写入仓库** |
| 远端实机验证 | Paramiko SSH 只读通道 + HTTP API 实测；覆盖健康/硬件/鉴权/流代理/转码/FFmpeg 实参/像素级烧录/SSRF 绕过 |
| 像素级验证 | 本地 `ffmpeg` 渲染帧与对照帧逐像素比对，判定字幕是否真正烧录 |

### A.2 审计过程中对子审计结论的修正

子审计报告将字幕烧录链判定为"滤镜链运行时极可能整条失败 → 作业 Failed"。**实机证据显示这是不准确的**：实际行为更隐蔽且更糟——

| 维度 | 子审计推测 | 实机实测结论 |
|---|---|---|
| 失败形态 | 整条滤镜链失败，作业状态 Failed | **作业正常 running/succeeded**，外部无任何异常 |
| 字幕去向 | — | `-sn` 显式丢弃，**字幕彻底消失** |
| 触发条件 | 图形字幕路径 | **外挂文本字幕（SSA/ASS）同样触发**（序号被 `filter(!is_external)` 过滤为 `None`） |
| API 表现 | — | 对外仍返回 `"subtitle_mode":"burn_in"`，**宣称成功** |

修正后的定级仍为 High，但性质从"显式失败"变为"**静默失效 + 契约不一致**"——对用户的影响更隐蔽，定位难度更高。

### A.3 审计操作合规声明

- 本地：未执行 `git commit/checkout/reset/stash`，未修改任何仓库文件；构建产物写入系统临时目录；`git status` 审计前后均为空。
- 远端：仅执行只读查询与 HTTP API 调用；创建的 3 个测试播放会话与 2 个转码作业**均在验证后主动删除**（`DELETE .../playback/sessions/{id}` → HTTP 204）。
- 远端清理验证：`ffmpeg_count=0`、`/app/cache/transcode` 仅剩 `fframes/` 与 `subtitles/`（与审计前一致）、`media_servers=3`、`playback_history=37`（与审计前一致）。
- 唯一远端数据增量：`transcode_jobs` 表由 64 增至 66 行，为本次实测转码作业的审计留痕（该表为应用运行日志，非业务数据）。

---

## 附录 B　资深工程师复审与勘误记录（2026-12-08）

对本报告进行逐条源码与多媒体工程复核后，确认报告**抓住了多项高价值真实缺陷**，但同时存在**多处事实错误、多媒体工程误判与不可执行建议**，特此勘误并记录已落地的修复结果：

### B.1 报告中的错误与误判勘误

| 原报告位置 | 原表述 | 复审客观事实与纠正 |
|---|---|---|
| §3.2 H-03（L213）、§8.2 #3 | 称 `overlay` 滤镜为 `VV->V` 传入 `[0:s:N]` 无效，并建议统一改用 `libass subtitles=` 或 `graphicsub2text` | **双重多媒体技术误判**：① 在 FFmpeg 中，`[0:v:0][0:s:N]overlay` 正是烧录 **图形字幕（PGS/VobSub/DVB）** 的官方标准滤镜（FFmpeg 解码器将位图字幕转为 RGBA 帧送入 `overlay`）；② `libass` 仅支持**文本字幕（SRT/ASS/VTT）**，无法烧录 PGS 图形字幕；③ 上游 FFmpeg **根本不存在 `graphicsub2text`**。正确架构为按字幕类型分流：**文本字幕走 `libass subtitles=`，图形字幕走 `[0:v:0][0:s:N]overlay`**。 |
| §3.2 H-04（L226）、§8.2 #4 | 建议将 FFmpeg 令牌「改用 `-headers` 文件输入（`-headers <文件>`）或 stdin 传入」 | **不可执行建议**：FFmpeg HTTP 协议的 `-headers` 仅接受纯字符串头内容，**不支持传入文件路径，也无法通过 stdin 传递 HTTP 请求头**；照此修改会导致全部转码失败。正确修复为统一经内部桥接端点 `/api/v1/internal/sessions/{id}/raw` 配合单会话随机 `X-Bridge-Token` 转发。 |
| §3.3 M-02、§4.3 | 将 `HEVC Main 10`（10-bit 4:2:0）等同于 H.264 10-bit 要求一并拦截，并质疑 4K HEVC Remux PASS | **编解码生态误判**：主流桌面 GPU（Intel 6代+/N5095A、NVIDIA Pascal+、AMD Polaris+）与 Win11 Edge/Chrome **普遍原生硬解 HEVC Main 10**（绝大多数 4K 片源均为 Main 10），拦截 Main 10 会摧毁 4K 无损播放。真正应门控的是 **HEVC/AV1 的 4:4:4 / 4:2:2（Rext）及 12-bit（`bit_depth > 10`）**。 |
| §1.1（L24）、§4.3（L326, L335） | 称兼容性矩阵「共标注 16 项 PASS」「PGS 烧录行在实现缺陷下仍标为 PASS」 | **事实引用错误**：[playback-matrix.md](../compatibility/playback-matrix.md) 全表共 16 行，其中 **PASS 仅 13 行**；PGS 图形字幕行明确标注为「**单元测试已通过（待实测 PGS 样本）**」，从未标为 PASS。 |
| §3.4（L270） | 称历史 64 个转码作业中 49 个为 `cancelled` 属「异常高」需排查 | **HLS 领域常识误判**：在流媒体播放器中，用户切集、拖拽进度条（`-ss` 重建会话）、切换画质或中途退出都会立即取消旧 FFmpeg 作业释放 GPU/磁盘；高 `cancelled` 比例恰说明取消与防孤儿机制正常工作。 |
| §5.1（L352）vs §5.2 M-24 | §5.1 称「trait 共 17 方法，5 个适配器全部 17/17 覆写」，§5.2 又批 trait 提供默认实现 | **内部自相矛盾且计数错误**：`MediaServerAdapter` 实为 **18 个方法**，其中 `get_media_sources` 等 4 个方法有意提供默认实现以遵循 `AGENTS.md §7`（仅实现厂商支持的能力），并非 17/17 覆写，也非缺陷。 |
| §4.2 M-18 | 称 `canPlayType('hvc1')==''` 应覆盖否定 `MediaCapabilities` | **W3C 标准理解倒置**：`MediaCapabilities.decodingInfo` 是替代 `canPlayType` 的现代硬件解码探测 API；更严谨的补充方向是对 MSE 场景增加 `MediaSource.isTypeSupported` 校验。 |

### B.2 经复核属实且已完成的修复项

1. **H-01（CORS 收敛 + 可选鉴权）**：移除 `CorsLayer::allow_origin(Any)`，改为同源优先 + `SMP_ALLOWED_ORIGINS` 白名单；新增 `SMP_ADMIN_TOKEN` 可选管理鉴权中间件与 [ADR-0005](../adr/0005-lan-security-and-cors-policy.md)。
2. **H-02（SSRF IPv4-mapped IPv6 绕过）**：`crates/core/src/security.rs` 在 `IpAddr::V6` 分支补充 `to_ipv4_mapped().or_else(|| v6.to_ipv4())` 归一化拦截并新增单测。
3. **H-03（字幕烧录静默失效）**：实现文本字幕（外挂/内封 SRT/ASS/VTT）自动提取并走 `libass subtitles=` 烧录、内封图形字幕走 `[0:v:0][0:s:N]overlay` 烧录；若烧录条件不满足则显式返回错误，彻底消除静默丢字幕。
4. **H-04（FFmpeg argv 令牌泄露）**：所有转码与字幕提取统一经内部桥接 `/api/v1/internal/sessions/{id}/raw` + 单会话随机 `X-Bridge-Token` 转发，上游媒体服务器凭据与 `SMP_INTERNAL_TOKEN` 均不再出现在 FFmpeg `argv`。
5. **H-05（转码取消越权）**：`POST /api/v1/transcodes/{job_id}/cancel` 强制校验 `session_id` 并同步更新前端调用。
6. **H-06 / M-09 / M-12 / M-16 / M-17 / M-20**：并发上限改为单写锁原子检查与占位；FFmpeg `stderr` 统一经 `redact_text_secrets` 脱敏后再落库；播放会话增加 4 小时闲置回收与 256 上限；多级回退共享单次总超时截止时间；取消清理等待子进程退出信号；统一 `remux_uses_fmp4` 判定与 `api.rs` 常量时间比较。
7. **M-02 / M-07 / M-25**：放行 HEVC Main 10 同时拦截 HEVC/AV1 的 4:4:4/4:2:2/12-bit；对齐 [openapi.yaml](../api/openapi.yaml) 4 处路径并补齐 `components/schemas`；补全 [THIRD-PARTY-LICENSES.md](../THIRD-PARTY-LICENSES.md) 的 `clsx` 与 `tailwind-merge`。

---

*本报告基于 `main@6580ec7` 静态审计与 `192.168.9.165` 实机只读验证生成，并附 2026-12-08 复审勘误与整改闭环记录。*
