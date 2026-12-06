# ADR-0004: 多源精准搜索、HLS 拖拽稳定性、播放列表闭环与工坊短视频上传

- **状态**: 已采纳（Accepted）
- **日期**: 2026-12-06

## 背景

在实际多源部署（Emby + Jellyfin + 含近百个目录的 Samba SMB 共享）与日常观影过程中，暴露出以下典型痛点：
1. **搜索漏搜与交互割裂**：Samba/WebDAV 递归扫描在关键词过滤前达到 500 条即中断，导致后续文件夹完全搜不到；含 `;` 的 SMB 目录名会破坏 `smbclient -c "cd ...; ls"` 引发根目录重复递归；前端全局搜索会清空当前所选文件夹且无分页。
2. **HLS 拖拽触发 Shaka 3015**：进度条此前仅支持点击不支持拖拽；在 Remux/Transcode 切流跳转时，旧 `useEffect` 异步 `teardownPlayer()` 与新 `attach()` 竞态导致 `video.load()` 冲毁新 `MediaSource`（`MEDIA_SOURCE_OPERATION_THREW`），且 FFmpeg `+append_list` 在首片前产生多余 `#EXT-X-DISCONTINUITY`。
3. **字幕截断与连播体验缺失**：字幕渲染默认截断最后 5 行，且播放结束后缺少自动下一集/单集重播/返回列表能力。
4. **影院工坊扩展需求**：用户希望直接上传电脑本地短视频（≤ 200MB）经服务端硬件渲染导出并生成直链下载，在工坊中统一播放与删除。

## 决策

1. **统一多词搜索与范围联动交互**
   - 在 `smp-adapters` 提供 `split_search_tokens` / `primary_search_term`（CJK 权重 3 > 字母 2 > 数字 1）/ `matches_search_tokens`，全适配器统一支持空格多词 AND 匹配（标题 + 路径）。
   - Samba/WebDAV 改为 BFS 边扫边搜（同时匹配目录与视频文件，不再前置 500 条截断）；Samba 全面改用原生 `-D <目录>` 参数定位工作目录并修正尾部 7 字段剥离解析。
   - Emby/Jellyfin 始终传 `EnableTotalRecordCount=true`，子目录搜索强制 `Recursive=true`；局域网适配器统一 `.no_proxy()` 防止宿主机代理误劫持。
   - 前端提供媒体库内联搜索栏与 **`当前目录` / `当前服务器` / `全部媒体源`** 三档切换、服务器→目录分层导航、可点击面包屑、搜索结果路径提示及 **加载更多** 分页；文件管理页同步支持 **`仅当前层` / `含子目录`** 递归筛选。
2. **串行化 Shaka 生命周期与纯净 HLS 跳转**
   - `VideoPlayer.tsx` 引入 `playerLifecycleRef`、`attachEpochRef` 与 `seekOpIdRef`，严格串行销毁与挂载，先卸载旧 Shaka 再取消旧转码任务，并支持 Remux 遇 MSE `3014/3015` 自动静默降级 1080p 转码一次。
   - `ffmpeg_args.rs` 增加 `-fflags +genpts`、`-avoid_negative_ts make_zero`，移除 `+append_list` 消除首片前 `#EXT-X-DISCONTINUITY`；转码器取消任务后自动清理目录，启动时自动清扫孤儿缓存目录。
   - 修复 Jellyfin/Emby 外挂字幕占 `index 0` 时的音频相对序号映射（`0:a:{ordinal}?`）与 UTF-8 BOM WebVTT 字幕解析。
3. **完整字幕显示与播放结束行为**
   - `vtt.ts` 还原 ASS `\N`/`\n`/`\h`，默认全量显示不截断并提供 **全部显示 / 精简（≤4行）** 切换；播放器新增上/下一个、重播按钮与 4 种持久化结束行为（`auto_next` / `replay` / `return_back` / `stay`）。
4. **工坊本地短视频上传渲染导出**
   - 新增 `POST /api/v1/extensions/fframes/render-upload`（流式落盘 ≤ 200MB、校验扩展名、渲染完毕立即清理临时上传文件）与 `?download=1` 附件下载，保持 `fframes` 扩展隔离边界不变。

## 影响与权衡

- **优点**：多源搜索准确度与速度大幅提升；拖拽进度条彻底消除 Shaka 3015；缓存空间自动回收不再无限增长；BuildKit 缓存挂载让双容器后端增量构建从 10+ 分钟降至约 1 分钟。
- **权衡**：多关键词查询 Emby/Jellyfin/Plex 时需先用高区分度主词拉取最多 200 条候选再本地过滤，若主词命中超过 200 条则仅在候选窗口内匹配，但结合中文高权重策略在绝大多数家庭媒体库中命中精准。
