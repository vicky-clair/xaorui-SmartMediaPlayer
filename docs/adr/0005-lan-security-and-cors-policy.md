# ADR-0005：局域网安全边界、CORS 收敛与转码凭据隔离

- **状态**：已接受并实施
- **日期**：2026-12-08

## 背景（Context）

2026-12-08 安全审计指出：
1. `CorsLayer` 原配置为 `allow_origin(Any)`，即使服务部署于家庭局域网内，当用户浏览器同时访问外部恶意网页时，恶意脚本可通过跨域预检直接调用 `http://<LAN-IP>:18085/api/v1/*` 执行删除媒体、篡改配置等破坏性操作。
2. 转码器调用 FFmpeg 拉取 Emby/Jellyfin/Plex 上游媒体流时，原先将上游认证请求头经 `-headers` 传入命令行，导致上游令牌短暂出现在容器 `/proc/<pid>/cmdline` 中。
3. `POST /api/v1/transcodes/{job_id}/cancel` 原先未校验 `session_id`，任意调用方仅凭列表中的 `job_id` 即可终止他人转码作业。

## 决策（Decision）

1. **严格收敛 CORS 为同源优先 + 显式白名单**：
   - 移除 `allow_origin(Any)`，仅放行本地开发源（`http://localhost:5173` / `http://127.0.0.1:5173`）与 `SMP_ALLOWED_ORIGINS` 环境变量显式配置的来源；
   - 同源部署的 Web UI 无需额外 CORS 放行即可正常工作，彻底阻断浏览器跨源攻击。
2. **可选管理鉴权中间件（`SMP_ADMIN_TOKEN`）**：
   - 保持家庭可信局域网默认零配置开箱体验；
   - 当部署者设置 `SMP_ADMIN_TOKEN` 时，自动对所有管理/写接口强制校验 `X-Admin-Token` 或 `Authorization: Bearer`（常量时间比较），仅放行 `/health`、自带独立鉴权的 `/internal/*` 及 `<video>`/`<img>` 拉取的媒体流 GET 端点。
3. **全媒体源统一内网桥接 + 单会话随机 `X-Bridge-Token`**：
   - Emby / Jellyfin / Plex / WebDAV / Samba 的所有转码与字幕提取请求统一经 `/api/v1/internal/sessions/{session_id}/raw` 代理；
   - FFmpeg 仅携带单会话 256-bit 随机 `X-Bridge-Token`（会话结束即失效），确保上游媒体服务器凭据与 `SMP_INTERNAL_TOKEN` 绝不进入 FFmpeg 进程 `argv`。
4. **强制校验转码取消归属**：
   - `POST /api/v1/transcodes/{job_id}/cancel` 强制要求携带 `session_id` 查询参数并由转码器校验归属一致后才允许取消。

## 权衡（Trade-offs）

- **优点**：在不破坏家庭局域网零登录体验的前提下，彻底堵死恶意网页跨源利用、FFmpeg `argv` 令牌泄露、IPv4-mapped IPv6 SSRF 绕过与越权取消作业；同时为高敏感部署提供 `SMP_ADMIN_TOKEN` 一键开启认证。
- **代价**：所有转码流多经过一次容器间 loopback/内网 HTTP 零拷贝管道（`smp-internal` 千兆级内网，延迟 < 1ms，CPU 开销可忽略）。
