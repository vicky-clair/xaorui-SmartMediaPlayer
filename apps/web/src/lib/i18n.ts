/**
 * 中 / 英 / 日三语国际化字典与语言持久化工具。
 */
export type Locale = 'zh' | 'en' | 'ja';

export const LOCALE_OPTIONS: { id: Locale; label: string }[] = [
  { id: 'zh', label: '中文' },
  { id: 'en', label: 'English' },
  { id: 'ja', label: '日本語' },
];

const LOCALE_STORAGE_KEY = 'smp_locale_v1';

export function loadSavedLocale(): Locale {
  try {
    const saved = localStorage.getItem(LOCALE_STORAGE_KEY) as Locale | null;
    if (saved === 'zh' || saved === 'en' || saved === 'ja') return saved;
  } catch {
    // ignore
  }
  const nav = (typeof navigator !== 'undefined' ? navigator.language : 'zh').toLowerCase();
  if (nav.startsWith('ja')) return 'ja';
  if (nav.startsWith('en')) return 'en';
  return 'zh';
}

export function saveLocale(locale: Locale): void {
  document.documentElement.lang = locale === 'zh' ? 'zh-CN' : locale === 'ja' ? 'ja' : 'en';
  try {
    localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  } catch {
    // ignore
  }
}

export interface Messages {
  nav: {
    home: string;
    library: string;
    files: string;
    studio: string;
    servers: string;
    settings: string;
    searchPlaceholder: string;
    hwAccelBadge: (accel: string) => string;
    swReadyBadge: string;
    hwTooltip: string;
    close: string;
  };
  home: {
    welcomeTitle: string;
    welcomeDesc: string;
    connectServer: string;
    openStudio: string;
    studioShowcase: string;
    customizeRender: string;
    libraries: string;
    continueWatching: string;
    recentlyAdded: string;
    emptyRecent: string;
    allMedia: string;
    searchPrefix: string;
    back: string;
    emptyLibrary: string;
    preparingStream: string;
    loadMediaError: string;
    startPlayError: string;
  };
  library: {
    sortLabel: string;
    sortTitle: string;
    sortDateAdded: string;
    sortDateModified: string;
    sortReleaseDate: string;
    sortRating: string;
    sortRuntime: string;
    sortAsc: string;
    sortDesc: string;
    viewGrid: string;
    viewCompact: string;
    viewDetail: string;
    modifiedAt: string;
    addedAt: string;
    playNow: string;
    openFolder: string;
    folderTag: string;
    totalCount: (n: number) => string;
    showingCount: (shown: number, total: number) => string;
    allServers: string;
    searchPlaceholderScope: (scope: string) => string;
    searchScopeCurrent: string;
    searchScopeServer: string;
    searchScopeAll: string;
    searchBtn: string;
    clearSearch: string;
    searchEmptyHint: (kw: string, scope: string) => string;
    trySearchAll: string;
    loadMore: (remaining: number) => string;
    loadingMore: string;
    expandFolders: (total: number) => string;
    collapseFolders: string;
  };
  detail: {
    browseEpisodes: string;
    resumePlay: (t: string) => string;
    playNow: string;
    playFromStart: string;
    audioTrack: string;
    subtitleTrack: string;
    subtitlesOff: string;
    burnInTag: string;
    trackLabel: (n: number) => string;
  };
  player: {
    switchingStream: string;
    buffering: string;
    retryTranscode: string;
    back: string;
    nativeError: string;
    shakaError: (code: string) => string;
    hlsLoadError: (msg: string) => string;
    noMseError: string;
    switchError: string;
    statsTitle: string;
    statsButton: string;
    deliveryMethod: string;
    decisionReason: string;
    serverHwAccel: string;
    browserHwDecode: string;
    subtitleMode: string;
    subtitles: string;
    subtitleTracks: string;
    subtitlesOff: string;
    burnInBadge: string;
    subOffset: string;
    subOffsetReset: string;
    subFontSize: string;
    audio: string;
    audioSelect: string;
    speed: string;
    normalSpeed: string;
    quality: string;
    qualityMode: string;
    qAuto: string;
    qRemux: string;
    playPause: string;
    rewind10: string;
    forward10: string;
    mute: string;
    pip: string;
    fullscreen: string;
    exitFullscreen: string;
    webFullscreen: string;
    exitWebFullscreen: string;
    theaterMode: string;
    exitTheaterMode: string;
    playerSettings: string;
    aspectRatio: string;
    fitContain: string;
    fitCover: string;
    fitFill: string;
    loopPlay: string;
    mirrorFlip: string;
    snapshot: string;
    snapshotSaved: string;
    videoAdjust: string;
    brightness: string;
    contrast: string;
    saturation: string;
    resetAdjust: string;
    shortcutsTitle: string;
    on: string;
    off: string;
    theaterNowPlaying: string;
    theaterQuickBar: string;
    endBehavior: string;
    endAutoNext: string;
    endReplay: string;
    endReturn: string;
    endStay: string;
    prevVideo: string;
    nextVideo: string;
    replayNow: string;
    playbackFinished: string;
    upNextCountdown: (title: string, secs: number) => string;
    playNextNow: string;
    cancelAutoNext: string;
    returnToList: string;
    subDisplayMode: string;
    subModeFull: string;
    subModeCompact: string;
  };
  carousel: {
    featuredBadge: string;
    resumeBadge: string;
    studioBadge: string;
    localBadge: string;
    playNow: string;
    viewDetails: string;
    openFiles: string;
    localSlideTitle: string;
    localSlideDesc: string;
    prevSlide: string;
    nextSlide: string;
  };
  studio: {
    badge: string;
    title: string;
    desc: string;
    engineReady: string;
    playbackOnly: string;
    introTitle: string;
    introSubtitle: string;
    mainTitleLabel: string;
    mainTitlePlaceholder: string;
    subTitleLabel: string;
    subTitlePlaceholder: string;
    draftLabel: string;
    renderingIntro: string;
    renderAndPlayIntro: string;
    syncTitle: string;
    syncSubtitle: string;
    syncFeature1Title: string;
    syncFeature1Desc: string;
    syncFeature2Title: string;
    syncFeature2Desc: string;
    syncFeature3Title: string;
    syncFeature3Desc: string;
    syncGuidePrefix: string;
    syncGuideSuffix: string;
    playSyncNow: string;
    rerenderSync: string;
    renderSync: string;
    renderingSync: string;
    renderedClips: (count: number) => string;
    emptyClips: string;
    syncTag: string;
    introTag: string;
    uploadTag: string;
    vttTag: string;
    downloadClip: string;
    copyLink: string;
    linkCopied: string;
    deleteClip: string;
    uploadTitle: string;
    uploadSubtitle: string;
    pickFileLabel: string;
    pickFileHint: string;
    changeFile: string;
    outputResolution: string;
    startSecsLabel: string;
    durationSecsLabel: string;
    prependIntroLabel: string;
    uploadAndRenderBtn: string;
    uploadingPct: (pct: number) => string;
    renderingUpload: string;
    uploadSuccessTitle: string;
    downloadUrlLabel: string;
    playRenderedNow: string;
    uploadFailed: string;
    fileTooLarge: string;
    renderIntroFailed: string;
    renderSyncFailed: string;
    deleteFailed: string;
    templates: { title: string; subtitle: string }[];
  };
  servers: {
    connectedTitle: string;
    emptyServers: string;
    userPrefix: string;
    tokenAuth: string;
    deleteServer: string;
    addTitle: string;
    serverUrlLabel: string;
    displayNameLabel: string;
    displayNamePlaceholder: string;
    authPassword: string;
    authApiKey: string;
    username: string;
    password: string;
    apiKeyLabel: string;
    apiKeyPlaceholder: string;
    jellyfinApiKeyLabel: string;
    jellyfinApiKeyPlaceholder: string;
    plexPinBtn: string;
    plexOpenAuth: (code: string) => string;
    plexCheckPin: string;
    plexTokenPlaceholder: string;
    webdavUrlPlaceholder: string;
    smbUrlPlaceholder: string;
    webdavHint: string;
    smbHint: string;
    domainLabel: string;
    domainPlaceholder: string;
    optionalAuthHint: string;
    guestAuth: string;
    testBtn: string;
    saveBtn: string;
    testOk: (name: string, ver: string, authed: boolean) => string;
    testFailed: string;
    savedOk: string;
    saveFailed: string;
    pinSuccess: string;
    pinPending: string;
    pinFailed: string;
  };
  settings: {
    prefsTitle: string;
    savedNotice: string;
    preferDirectPlay: string;
    preferHwAccel: string;
    allowSwFallback: string;
    defaultSubSize: string;
    maxTranscodeHeight: string;
    maxBitrateKbps: string;
    saveBtn: string;
    serverHwTitle: string;
    reprobe: string;
    recommendedStrategy: string;
    verified: string;
    unverified: string;
    encoders: string;
    probingServerHw: string;
    browserDecodeTitle: string;
    browserLabel: string;
    supported: string;
    unsupported: string;
    hwDecode: string;
    swDecode: string;
    supportedAudio: string;
    probingBrowser: string;
    recentJobs: string;
    accelPrefix: string;
    fallbackTag: string;
    cancel: string;
    fframesTitle: string;
    installed: string;
    optionalOff: string;
  };
  files: {
    title: string;
    desc: string;
    modeServer: string;
    modeLocal: string;
    noServers: string;
    goAddServer: string;
    selectServer: string;
    scanLibrary: string;
    scanTriggered: string;
    rootLabel: string;
    filterPlaceholder: string;
    newFolder: string;
    newFolderTitle: string;
    newFolderPlaceholder: string;
    rename: string;
    renameTitle: string;
    move: string;
    moveTitle: string;
    moveTargetLabel: string;
    moveRootOption: string;
    editMeta: string;
    editMetaTitle: string;
    metaTitleLabel: string;
    metaYearLabel: string;
    metaOverviewLabel: string;
    deleteBtn: string;
    confirmDeleteTitle: string;
    confirmDeleteLocalWarn: (path: string, isDir: boolean) => string;
    confirmDeleteServerWarn: (title: string, serverName: string) => string;
    confirmPermanentBtn: string;
    cancel: string;
    save: string;
    create: string;
    play: string;
    openFolder: string;
    emptyFolder: string;
    emptyLocalHint: string;
    noRoots: string;
    colName: string;
    colType: string;
    colSize: string;
    colActions: string;
    kindFolder: string;
    kindVideo: string;
    kindAudio: string;
    kindSubtitle: string;
    kindImage: string;
    kindOther: string;
    opFailed: string;
    filterCurrentOnly: string;
    filterRecursive: string;
    filterRecursivePlaceholder: string;
  };
}

const zh: Messages = {
  nav: {
    home: '首页',
    library: '媒体库',
    files: '文件管理',
    studio: '影院工坊',
    servers: '服务器',
    settings: '设置',
    searchPlaceholder: '搜索影片、剧集...',
    hwAccelBadge: (a) => `${a.toUpperCase()} 硬件加速`,
    swReadyBadge: '软解就绪',
    hwTooltip: '查看硬件加速详情',
    close: '关闭',
  },
  home: {
    welcomeTitle: '欢迎使用 SmartMediaPlayer',
    welcomeDesc:
      '连接你现有的 Emby、Jellyfin、Plex、WebDAV 或 Samba (SMB) 共享，享受原生 Direct Play、无损 Remux、硬件加速转码、文件夹管理与多字幕同步播放体验。',
    connectServer: '连接媒体服务器 / WebDAV / SMB',
    openStudio: '打开影院工坊',
    studioShowcase: '影院片头与同步校准测试',
    customizeRender: '自定义生成 →',
    libraries: '媒体库',
    continueWatching: '继续观看',
    recentlyAdded: '最近添加',
    emptyRecent: '暂无可展示的媒体内容。',
    allMedia: '全部媒体',
    searchPrefix: '搜索',
    back: '返回',
    emptyLibrary: '当前分类没有找到媒体项目。',
    preparingStream: '正在评估播放策略并准备流...',
    loadMediaError: '加载媒体列表失败',
    startPlayError: '启动播放失败',
  },
  library: {
    sortLabel: '排序',
    sortTitle: '按名称',
    sortDateAdded: '按添加日期',
    sortDateModified: '按修改时间',
    sortReleaseDate: '按发行年份',
    sortRating: '按评分',
    sortRuntime: '按时长',
    sortAsc: '正序',
    sortDesc: '倒序',
    viewGrid: '海报网格',
    viewCompact: '紧凑墙',
    viewDetail: '详细列表',
    modifiedAt: '修改',
    addedAt: '添加',
    playNow: '播放',
    openFolder: '打开',
    folderTag: '文件夹',
    totalCount: (n) => `共 ${n} 项`,
    showingCount: (shown, total) => `已显示 ${shown} / 共 ${total} 项`,
    allServers: '全部媒体源',
    searchPlaceholderScope: (scope) => `在「${scope}」内搜索...（支持空格多词）`,
    searchScopeCurrent: '当前目录',
    searchScopeServer: '当前服务器',
    searchScopeAll: '全部媒体源',
    searchBtn: '搜索',
    clearSearch: '清除搜索',
    searchEmptyHint: (kw, scope) => `在「${scope}」中未找到包含「${kw}」的内容`,
    trySearchAll: '切换到「全部媒体源」搜索',
    loadMore: (remaining) => `加载更多（还有 ${remaining} 项）`,
    loadingMore: '正在加载更多...',
    expandFolders: (total) => `展开全部 ${total} 个目录`,
    collapseFolders: '收起目录',
  },
  detail: {
    browseEpisodes: '浏览剧集',
    resumePlay: (t) => `继续播放 (${t})`,
    playNow: '立即播放',
    playFromStart: '从头播放',
    audioTrack: '音轨',
    subtitleTrack: '字幕',
    subtitlesOff: '关闭字幕',
    burnInTag: ' · 需烧录',
    trackLabel: (n) => `轨道 #${n}`,
  },
  player: {
    switchingStream: '正在切换流...',
    buffering: '正在缓冲...',
    retryTranscode: '转码重试 (1080p)',
    back: '返回',
    nativeError: '原生播放失败，请尝试切换至「原画封装 (Remux)」或「1080p」模式',
    shakaError: (c) => `播放器错误 (Shaka ${c})`,
    hlsLoadError: (m) => `加载 HLS 流失败: ${m}`,
    noMseError: '当前浏览器不支持 MSE / Shaka Player 播放 HLS 流',
    switchError: '切换流失败',
    statsTitle: '播放诊断信息',
    statsButton: '播放信息',
    deliveryMethod: '流交付方式',
    decisionReason: '决策原因',
    serverHwAccel: '服务端硬件加速',
    browserHwDecode: '浏览器硬解支持',
    subtitleMode: '字幕模式',
    subtitles: '字幕',
    subtitleTracks: '字幕轨道',
    subtitlesOff: '关闭字幕',
    burnInBadge: ' · 烧录',
    subOffset: '时间偏移',
    subOffsetReset: '点击重置',
    subFontSize: '字幕字号',
    audio: '音轨',
    audioSelect: '音轨选择',
    speed: '倍速',
    normalSpeed: '(正常)',
    quality: '画质',
    qualityMode: '画质 / 模式',
    qAuto: '自动 (智能决策)',
    qRemux: '原画封装 (Remux)',
    playPause: '播放 / 暂停 (Space)',
    rewind10: '后退 10 秒',
    forward10: '前进 10 秒',
    mute: '静音 (M)',
    pip: '画中画',
    fullscreen: '全屏 (F)',
    exitFullscreen: '退出全屏 (F)',
    webFullscreen: '网页全屏 (W)',
    exitWebFullscreen: '退出网页全屏 (W)',
    theaterMode: '影院模式 (T)',
    exitTheaterMode: '退出影院模式 (T)',
    playerSettings: '播放设置',
    aspectRatio: '画面比例',
    fitContain: '自适应',
    fitCover: '铺满裁剪',
    fitFill: '拉伸填满',
    loopPlay: '单集循环 (L)',
    mirrorFlip: '水平镜像',
    snapshot: '截取当前帧',
    snapshotSaved: '已保存视频截图',
    videoAdjust: '画面调节',
    brightness: '亮度',
    contrast: '对比度',
    saturation: '饱和度',
    resetAdjust: '重置画质',
    shortcutsTitle: '快捷键',
    on: '开',
    off: '关',
    theaterNowPlaying: '正在影院模式播放',
    theaterQuickBar: '影院信息与快捷控制',
    endBehavior: '播放结束动作',
    endAutoNext: '自动下一个',
    endReplay: '重新播放',
    endReturn: '回到原界面',
    endStay: '停留结束页',
    prevVideo: '上一个视频',
    nextVideo: '下一个视频',
    replayNow: '重新播放本片',
    playbackFinished: '播放已结束',
    upNextCountdown: (title, secs) => `${secs} 秒后自动播放下一个：${title}`,
    playNextNow: '立即播放下一个',
    cancelAutoNext: '取消自动连播',
    returnToList: '返回原界面',
    subDisplayMode: '字幕显示',
    subModeFull: '全部显示',
    subModeCompact: '精简 (≤4行)',
  },
  carousel: {
    featuredBadge: '精选推荐',
    resumeBadge: '继续观看',
    studioBadge: '影院工坊',
    localBadge: '本地媒体库',
    playNow: '立即播放',
    viewDetails: '查看详情',
    openFiles: '打开文件管理',
    localSlideTitle: '本地挂载媒体目录即点即播',
    localSlideDesc:
      '已挂载宿主机视频目录，支持文件夹层级浏览、重命名、移动、二次确认删除及 HTTP 206 流式直通播放。',
    prevSlide: '上一张',
    nextSlide: '下一张',
  },
  studio: {
    badge: 'fframes 可选渲染工坊',
    title: '影院片头与校准测试',
    desc: '独立于核心播控管线的可选渲染扩展：在线定制私人影院开场片头，或运行帧级音画 / WebVTT 字幕同步校准。',
    engineReady: 'fframes 渲染引擎就绪',
    playbackOnly: '仅回放已渲染片源',
    introTitle: '自定义影院片头',
    introSubtitle: '1080p 30fps · 6 秒开场光圈动效与和弦音效',
    mainTitleLabel: '影院主标题',
    mainTitlePlaceholder: '例如：我的私人影院',
    subTitleLabel: '副标题 / 规格标语',
    subTitlePlaceholder: '例如：4K HDR · Direct Play · Intel VAAPI',
    draftLabel: '快速草稿 (540p，渲染更快)',
    renderingIntro: '正在渲染片头...',
    renderAndPlayIntro: '生成并播放片头',
    syncTitle: '音画 / 字幕同步校准测试片',
    syncSubtitle: '1080p 30fps · 10 秒精密游标 + 配套 WebVTT 字幕',
    syncFeature1Title: '整秒 1kHz 滴声',
    syncFeature1Desc: '1s–9s 帧级校准音',
    syncFeature2Title: '±5 帧逐帧游标',
    syncFeature2Desc: '精确识别 33ms 偏移',
    syncFeature3Title: 'WebVTT 校准轨',
    syncFeature3Desc: '可实时测试 ±0.25s',
    syncGuidePrefix: '播放时观察扫描激光针经过 ',
    syncGuideSuffix: ' 中心闪光点是否与滴声、下方字幕同时重合；可在播放器右下角「字幕」面板微调时间偏移。',
    playSyncNow: '立即播放校准',
    rerenderSync: '重新渲染校准片',
    renderSync: '生成校准测试片',
    renderingSync: '正在渲染校准片...',
    renderedClips: (n) => `已生成的片源 (${n})`,
    emptyClips: '尚未生成片头或校准测试片，点击上方按钮即可渲染。',
    syncTag: '同步校准',
    introTag: '影院片头',
    uploadTag: '本地渲染',
    vttTag: 'WebVTT 字幕',
    downloadClip: '下载 MP4',
    copyLink: '复制下载链接',
    linkCopied: '已复制链接',
    deleteClip: '删除片段',
    uploadTitle: '上传本地短视频渲染与导出',
    uploadSubtitle: '从电脑选择短视频上传（≤ 200 MB），经服务器 VAAPI / H.264 渲染封装为快启 MP4，可选拼接 6 秒私人影院片头并生成直链下载',
    pickFileLabel: '点击或拖拽选择电脑内的短视频',
    pickFileHint: '支持 MP4 / MOV / MKV / WebM / FLV / TS，单个文件上限 200 MB',
    changeFile: '更换视频',
    outputResolution: '输出分辨率',
    startSecsLabel: '起始秒数（可选）',
    durationSecsLabel: '截取时长秒（可选）',
    prependIntroLabel: '在视频开头自动拼接 6 秒自定义影院片头',
    uploadAndRenderBtn: '上传并渲染成片',
    uploadingPct: (pct) => `正在上传 ${pct}%...`,
    renderingUpload: '正在服务器渲染封装成片...',
    uploadSuccessTitle: '渲染完成，可直接下载或在下方片源库播放/删除',
    downloadUrlLabel: '下载地址',
    playRenderedNow: '立即播放',
    uploadFailed: '上传渲染失败',
    fileTooLarge: '所选文件超过 200 MB 上限，请选择更小的短视频',
    renderIntroFailed: '渲染影院片头失败',
    renderSyncFailed: '渲染同步校准片失败',
    deleteFailed: '删除失败',
    templates: [
      { title: '我的私人影院', subtitle: '4K HDR  ·  Direct Play  ·  Intel VAAPI' },
      { title: 'HOME CINEMA', subtitle: 'SMARTMEDIAPLAYER  ·  LOSSLESS REMUX' },
      { title: '周末放映厅', subtitle: '原画直通  ·  精准字幕同步' },
    ],
  },
  servers: {
    connectedTitle: '已连接的媒体服务器',
    emptyServers: '尚未添加 Emby、Jellyfin、Plex、WebDAV 或 Samba (SMB) 媒体源，请在下方配置连接。',
    userPrefix: '用户',
    tokenAuth: 'Token 认证',
    deleteServer: '删除服务器',
    addTitle: '添加媒体服务器',
    serverUrlLabel: '服务器地址',
    displayNameLabel: '显示名称（可选）',
    displayNamePlaceholder: '默认读取服务器名称',
    authPassword: '账号密码登录',
    authApiKey: 'API Key',
    username: '用户名',
    password: '密码',
    apiKeyLabel: 'Emby API Key',
    apiKeyPlaceholder: '在 Emby 控制台 -> API 密钥中创建',
    jellyfinApiKeyLabel: 'Jellyfin API Key',
    jellyfinApiKeyPlaceholder: '在 Jellyfin 控制台 -> API 密钥中创建',
    plexPinBtn: '使用 Plex PIN 授权登录',
    plexOpenAuth: (code) => `打开 Plex 授权页 (PIN: ${code})`,
    plexCheckPin: '检查授权状态',
    plexTokenPlaceholder: '通过 PIN 授权自动填充，或手动输入 X-Plex-Token',
    webdavUrlPlaceholder: 'http://192.168.1.100:5244/dav/Movies',
    smbUrlPlaceholder: 'smb://192.168.1.100/Movies',
    webdavHint: '支持 Alist、Nextcloud、群晖/威联通/飞牛 WebDAV；如开启匿名访问，用户名和密码可留空。',
    smbHint: '支持局域网 NAS / Windows SMB2/SMB3 共享（格式：smb://主机IP/共享名 或 smb://主机IP/共享名/子目录）；匿名/访客共享可将用户名和密码留空。',
    domainLabel: '工作组 / 域（可选）',
    domainPlaceholder: '例如：WORKGROUP',
    optionalAuthHint: '（匿名访问可留空）',
    guestAuth: '访客 / 匿名',
    testBtn: '测试连接',
    saveBtn: '保存服务器',
    testOk: (name, ver, authed) =>
      `连接成功：${name} (v${ver})${authed ? ' · 认证通过' : ' · 服务器可达'}`,
    testFailed: '连接失败',
    savedOk: '媒体服务器已添加并加密保存凭据',
    saveFailed: '保存失败',
    pinSuccess: 'Plex PIN 授权成功，已自动填入访问令牌',
    pinPending: '尚未完成 Plex 网页授权，请在浏览器确认后重试',
    pinFailed: '检查 PIN 失败',
  },
  settings: {
    prefsTitle: '播放与转码偏好',
    savedNotice: '已保存',
    preferDirectPlay: '优先原画直通 (Direct Play)',
    preferHwAccel: '优先服务端硬件加速 (VAAPI/QSV/NVENC)',
    allowSwFallback: '硬件加速失败时自动软解回退',
    defaultSubSize: '默认字幕字号',
    maxTranscodeHeight: '转码最大分辨率',
    maxBitrateKbps: '转码码率上限 (kbps)',
    saveBtn: '保存设置',
    serverHwTitle: '服务端硬件加速',
    reprobe: '重新检测',
    recommendedStrategy: '推荐策略：',
    verified: '已验证',
    unverified: '未通过',
    encoders: '编码器',
    probingServerHw: '正在连接转码服务探测硬件...',
    browserDecodeTitle: '浏览器客户端解码能力',
    browserLabel: '浏览器',
    supported: '支持',
    unsupported: '不支持',
    hwDecode: '硬件解码',
    swDecode: '软解',
    supportedAudio: '支持音频',
    probingBrowser: '正在探测浏览器能力...',
    recentJobs: '近期转码 / 封装任务',
    accelPrefix: '加速',
    fallbackTag: ' (已回退)',
    cancel: '取消',
    fframesTitle: 'fframes 可选渲染扩展',
    installed: '已安装',
    optionalOff: '可选未启用',
  },
  files: {
    title: '媒体文件与文件夹管理',
    desc: '按文件夹层级浏览 Emby / Jellyfin / Plex / WebDAV / Samba 媒体库，或直接管理容器挂载的受限媒体目录（新建、改名、移动、永久删除与即点即播）。',
    modeServer: '媒体库文件夹 (API)',
    modeLocal: '本地挂载目录',
    noServers: '尚未连接 Emby、Jellyfin、Plex、WebDAV 或 Samba 媒体源。',
    goAddServer: '前往添加服务器',
    selectServer: '选择服务器',
    scanLibrary: '刷新扫库',
    scanTriggered: '已触发媒体服务器重新扫描',
    rootLabel: '根目录',
    filterPlaceholder: '筛选当前目录...',
    newFolder: '新建文件夹',
    newFolderTitle: '新建文件夹',
    newFolderPlaceholder: '输入文件夹名称',
    rename: '重命名',
    renameTitle: '重命名项目',
    move: '移动',
    moveTitle: '移动到目录',
    moveTargetLabel: '目标文件夹路径（留空代表根目录）',
    moveRootOption: '/ (根目录)',
    editMeta: '编辑信息',
    editMetaTitle: '修改媒体条目元数据',
    metaTitleLabel: '标题',
    metaYearLabel: '年份（可选）',
    metaOverviewLabel: '简介',
    deleteBtn: '删除',
    confirmDeleteTitle: '确认永久删除',
    confirmDeleteLocalWarn: (p, isDir) =>
      `即将永久删除${isDir ? '文件夹及其全部子内容' : '文件'}「${p}」，此操作不可撤销！`,
    confirmDeleteServerWarn: (title, srv) =>
      `即将请求服务器「${srv}」永久删除条目「${title}」（若服务器开启了删档权限将同步删除磁盘文件），不可撤销！`,
    confirmPermanentBtn: '确认永久删除',
    cancel: '取消',
    save: '保存',
    create: '创建',
    play: '播放',
    openFolder: '打开',
    emptyFolder: '当前文件夹为空。',
    emptyLocalHint: '可在宿主机 ./media 目录（或 .env 中配置 SMP_MEDIA_DIR）放入影片与字幕文件后在此直接管理与播放。',
    noRoots: '未检测到可用的挂载媒体目录（请检查 docker-compose.yml 中的 /app/media 挂载）。',
    colName: '名称',
    colType: '类型',
    colSize: '大小',
    colActions: '操作',
    kindFolder: '文件夹',
    kindVideo: '视频',
    kindAudio: '音频',
    kindSubtitle: '字幕',
    kindImage: '图片',
    kindOther: '文件',
    opFailed: '操作失败',
    filterCurrentOnly: '仅当前层',
    filterRecursive: '含子目录',
    filterRecursivePlaceholder: '递归搜索当前及子目录...',
  },
};

const en: Messages = {
  nav: {
    home: 'Home',
    library: 'Libraries',
    files: 'Files',
    studio: 'Studio',
    servers: 'Servers',
    settings: 'Settings',
    searchPlaceholder: 'Search movies, shows...',
    hwAccelBadge: (a) => `${a.toUpperCase()} HW`,
    swReadyBadge: 'SW Ready',
    hwTooltip: 'View hardware acceleration status',
    close: 'Dismiss',
  },
  home: {
    welcomeTitle: 'Welcome to SmartMediaPlayer',
    welcomeDesc:
      'Connect Emby, Jellyfin, Plex, WebDAV, or Samba (SMB) shares for native Direct Play, lossless Remux, hardware-accelerated transcoding, folder management, and synced WebVTT subtitles.',
    connectServer: 'Connect Server / WebDAV / SMB',
    openStudio: 'Open Cinema Studio',
    studioShowcase: 'Cinema Intros & A/V Sync Calibration',
    customizeRender: 'Customize →',
    libraries: 'Libraries',
    continueWatching: 'Continue Watching',
    recentlyAdded: 'Recently Added',
    emptyRecent: 'No media items available yet.',
    allMedia: 'All Media',
    searchPrefix: 'Search',
    back: 'Back',
    emptyLibrary: 'No media items found in this view.',
    preparingStream: 'Evaluating playback strategy and preparing stream...',
    loadMediaError: 'Failed to load media items',
    startPlayError: 'Failed to start playback',
  },
  library: {
    sortLabel: 'Sort',
    sortTitle: 'Title',
    sortDateAdded: 'Date Added',
    sortDateModified: 'Modified Time',
    sortReleaseDate: 'Release Year',
    sortRating: 'Rating',
    sortRuntime: 'Duration',
    sortAsc: 'Asc',
    sortDesc: 'Desc',
    viewGrid: 'Poster Grid',
    viewCompact: 'Compact Wall',
    viewDetail: 'Detailed List',
    modifiedAt: 'Modified',
    addedAt: 'Added',
    playNow: 'Play',
    openFolder: 'Open',
    folderTag: 'Folder',
    totalCount: (n) => `${n} items`,
    showingCount: (shown, total) => `Showing ${shown} of ${total}`,
    allServers: 'All Sources',
    searchPlaceholderScope: (scope) => `Search in "${scope}"... (space-separated terms)`,
    searchScopeCurrent: 'Current Folder',
    searchScopeServer: 'Current Server',
    searchScopeAll: 'All Sources',
    searchBtn: 'Search',
    clearSearch: 'Clear',
    searchEmptyHint: (kw, scope) => `No results for "${kw}" in "${scope}"`,
    trySearchAll: 'Search across All Sources',
    loadMore: (remaining) => `Load More (${remaining} remaining)`,
    loadingMore: 'Loading more...',
    expandFolders: (total) => `Show all ${total} folders`,
    collapseFolders: 'Collapse',
  },
  detail: {
    browseEpisodes: 'Browse Episodes',
    resumePlay: (t) => `Resume (${t})`,
    playNow: 'Play Now',
    playFromStart: 'Play from Start',
    audioTrack: 'Audio Track',
    subtitleTrack: 'Subtitles',
    subtitlesOff: 'Off',
    burnInTag: ' · Burn-in',
    trackLabel: (n) => `Track #${n}`,
  },
  player: {
    switchingStream: 'Switching stream...',
    buffering: 'Buffering...',
    retryTranscode: 'Retry with Transcode (1080p)',
    back: 'Back',
    nativeError: 'Native playback failed. Try switching to Remux or 1080p Transcode.',
    shakaError: (c) => `Player error (Shaka ${c})`,
    hlsLoadError: (m) => `Failed to load HLS stream: ${m}`,
    noMseError: 'This browser does not support MSE / Shaka Player HLS playback.',
    switchError: 'Failed to switch stream',
    statsTitle: 'Playback Diagnostics',
    statsButton: 'Stats',
    deliveryMethod: 'Stream Delivery',
    decisionReason: 'Decision Reason',
    serverHwAccel: 'Server HW Accel',
    browserHwDecode: 'Browser HW Decode',
    subtitleMode: 'Subtitle Mode',
    subtitles: 'Subtitles',
    subtitleTracks: 'Subtitle Tracks',
    subtitlesOff: 'Off',
    burnInBadge: ' · Burn-in',
    subOffset: 'Timing Offset',
    subOffsetReset: 'Click to reset',
    subFontSize: 'Font Size',
    audio: 'Audio',
    audioSelect: 'Audio Tracks',
    speed: 'Speed',
    normalSpeed: '(Normal)',
    quality: 'Quality',
    qualityMode: 'Quality / Mode',
    qAuto: 'Auto (Smart Decision)',
    qRemux: 'Original Remux',
    playPause: 'Play / Pause (Space)',
    rewind10: 'Rewind 10s',
    forward10: 'Forward 10s',
    mute: 'Mute (M)',
    pip: 'Picture-in-Picture',
    fullscreen: 'Fullscreen (F)',
    exitFullscreen: 'Exit Fullscreen (F)',
    webFullscreen: 'Web Fullscreen (W)',
    exitWebFullscreen: 'Exit Web Fullscreen (W)',
    theaterMode: 'Theater Mode (T)',
    exitTheaterMode: 'Exit Theater Mode (T)',
    playerSettings: 'Playback Settings',
    aspectRatio: 'Aspect / Fit',
    fitContain: 'Fit',
    fitCover: 'Fill (Crop)',
    fitFill: 'Stretch',
    loopPlay: 'Loop Video (L)',
    mirrorFlip: 'Mirror Flip',
    snapshot: 'Capture Frame',
    snapshotSaved: 'Snapshot saved',
    videoAdjust: 'Color & Picture',
    brightness: 'Brightness',
    contrast: 'Contrast',
    saturation: 'Saturation',
    resetAdjust: 'Reset',
    shortcutsTitle: 'Shortcuts',
    on: 'On',
    off: 'Off',
    theaterNowPlaying: 'Playing in Theater Mode',
    theaterQuickBar: 'Cinema Info & Quick Controls',
    endBehavior: 'When Video Ends',
    endAutoNext: 'Auto Next',
    endReplay: 'Replay File',
    endReturn: 'Return Back',
    endStay: 'Stay Here',
    prevVideo: 'Previous Video',
    nextVideo: 'Next Video',
    replayNow: 'Replay Video',
    playbackFinished: 'Playback Finished',
    upNextCountdown: (title, secs) => `Playing next in ${secs}s: ${title}`,
    playNextNow: 'Play Next Now',
    cancelAutoNext: 'Cancel',
    returnToList: 'Back to List',
    subDisplayMode: 'Sub Display',
    subModeFull: 'Show All',
    subModeCompact: 'Compact (≤4)',
  },
  carousel: {
    featuredBadge: 'Featured',
    resumeBadge: 'Continue Watching',
    studioBadge: 'Cinema Studio',
    localBadge: 'Local Media',
    playNow: 'Play Now',
    viewDetails: 'Details',
    openFiles: 'Open File Manager',
    localSlideTitle: 'Instant Playback from Mounted Media Folders',
    localSlideDesc:
      'Browse, rename, move, or play videos directly from your mounted media folders with HTTP 206 byte-range streaming.',
    prevSlide: 'Previous slide',
    nextSlide: 'Next slide',
  },
  studio: {
    badge: 'Optional fframes Studio',
    title: 'Cinema Intros & Sync Calibration',
    desc: 'Isolated video-generation extension: render custom home-cinema title cards or run frame-accurate A/V & WebVTT subtitle sync checks.',
    engineReady: 'fframes Engine Ready',
    playbackOnly: 'Playback Only',
    introTitle: 'Custom Cinema Intro',
    introSubtitle: '1080p 30fps · 6s aperture motion graphics & cinema chord',
    mainTitleLabel: 'Cinema Title',
    mainTitlePlaceholder: 'e.g. Home Cinema',
    subTitleLabel: 'Subtitle / Specs',
    subTitlePlaceholder: 'e.g. 4K HDR · Direct Play · Intel VAAPI',
    draftLabel: 'Fast draft (540p, renders faster)',
    renderingIntro: 'Rendering intro...',
    renderAndPlayIntro: 'Render & Play Intro',
    syncTitle: 'A/V & Subtitle Sync Test',
    syncSubtitle: '1080p 30fps · 10s precision vernier + paired WebVTT cues',
    syncFeature1Title: '1kHz Integer Pip',
    syncFeature1Desc: 'Frame-locked 1s–9s ticks',
    syncFeature2Title: '±5f Vernier Strip',
    syncFeature2Desc: 'Spot 33ms drift visually',
    syncFeature3Title: 'WebVTT Sync Track',
    syncFeature3Desc: 'Test ±0.25s live offset',
    syncGuidePrefix: 'Watch the laser needle cross ',
    syncGuideSuffix:
      ' to check whether the flash, 1kHz pip, and subtitle line up; fine-tune timing in the player Subtitles menu.',
    playSyncNow: 'Play Sync Test',
    rerenderSync: 'Re-render Sync Clip',
    renderSync: 'Render Sync Clip',
    renderingSync: 'Rendering sync clip...',
    renderedClips: (n) => `Rendered Clips (${n})`,
    emptyClips: 'No rendered clips yet. Generate one above to preview.',
    syncTag: 'Sync Test',
    introTag: 'Cinema Intro',
    uploadTag: 'Rendered',
    vttTag: 'WebVTT Subs',
    downloadClip: 'Download MP4',
    copyLink: 'Copy URL',
    linkCopied: 'Copied',
    deleteClip: 'Delete clip',
    uploadTitle: 'Upload & Render Local Short Video',
    uploadSubtitle: 'Pick a short video from your PC (≤ 200 MB) to render into fast-start H.264/AAC MP4 via VAAPI/x264, optionally prepending a 6s cinema intro with a direct download URL',
    pickFileLabel: 'Click or drag a local short video here',
    pickFileHint: 'Supports MP4 / MOV / MKV / WebM / FLV / TS (max 200 MB)',
    changeFile: 'Change file',
    outputResolution: 'Target Resolution',
    startSecsLabel: 'Start sec (optional)',
    durationSecsLabel: 'Clip length sec (optional)',
    prependIntroLabel: 'Prepend 6s custom cinema intro before video',
    uploadAndRenderBtn: 'Upload & Render',
    uploadingPct: (pct) => `Uploading ${pct}%...`,
    renderingUpload: 'Rendering on server...',
    uploadSuccessTitle: 'Render complete! Download below or play/delete in the studio library.',
    downloadUrlLabel: 'Download URL',
    playRenderedNow: 'Play Now',
    uploadFailed: 'Failed to upload and render video',
    fileTooLarge: 'File exceeds the 200 MB upload limit',
    renderIntroFailed: 'Failed to render cinema intro',
    renderSyncFailed: 'Failed to render sync calibration clip',
    deleteFailed: 'Failed to delete clip',
    templates: [
      { title: 'HOME CINEMA', subtitle: '4K HDR  ·  Direct Play  ·  Intel VAAPI' },
      { title: 'SMARTMEDIAPLAYER', subtitle: 'LOSSLESS REMUX  ·  HARDWARE DECODE' },
      { title: 'MOVIE NIGHT', subtitle: 'NATIVE STREAM  ·  SYNCED SUBTITLES' },
    ],
  },
  servers: {
    connectedTitle: 'Connected Media Servers',
    emptyServers: 'No Emby, Jellyfin, Plex, WebDAV, or Samba (SMB) source configured yet. Add one below.',
    userPrefix: 'User',
    tokenAuth: 'Token Auth',
    deleteServer: 'Remove server',
    addTitle: 'Add Media Server',
    serverUrlLabel: 'Server URL',
    displayNameLabel: 'Display Name (optional)',
    displayNamePlaceholder: 'Defaults to server name',
    authPassword: 'Username & Password',
    authApiKey: 'API Key',
    username: 'Username',
    password: 'Password',
    apiKeyLabel: 'Emby API Key',
    apiKeyPlaceholder: 'Create in Emby Dashboard -> API Keys',
    jellyfinApiKeyLabel: 'Jellyfin API Key',
    jellyfinApiKeyPlaceholder: 'Create in Jellyfin Dashboard -> API Keys',
    plexPinBtn: 'Sign in with Plex PIN',
    plexOpenAuth: (code) => `Open Plex Auth (PIN: ${code})`,
    plexCheckPin: 'Check PIN Status',
    plexTokenPlaceholder: 'Filled automatically via PIN, or paste X-Plex-Token',
    webdavUrlPlaceholder: 'http://192.168.1.100:5244/dav/Movies',
    smbUrlPlaceholder: 'smb://192.168.1.100/Movies',
    webdavHint: 'Works with Alist, Nextcloud, Synology/QNAP/fnOS WebDAV. Leave username & password empty for anonymous access.',
    smbHint: 'Connects to LAN NAS / Windows SMB2/SMB3 shares (format: smb://host/share or smb://host/share/subdir). Leave credentials blank for guest access.',
    domainLabel: 'Workgroup / Domain (optional)',
    domainPlaceholder: 'e.g. WORKGROUP',
    optionalAuthHint: '(optional for guest)',
    guestAuth: 'Guest / Anonymous',
    testBtn: 'Test Connection',
    saveBtn: 'Save Server',
    testOk: (name, ver, authed) =>
      `Connected: ${name} (v${ver})${authed ? ' · Authenticated' : ' · Reachable'}`,
    testFailed: 'Connection failed',
    savedOk: 'Server added with encrypted credentials',
    saveFailed: 'Failed to save server',
    pinSuccess: 'Plex PIN authorized; token filled in',
    pinPending: 'Waiting for Plex authorization in browser',
    pinFailed: 'Failed to check Plex PIN',
  },
  settings: {
    prefsTitle: 'Playback & Transcode Preferences',
    savedNotice: 'Saved',
    preferDirectPlay: 'Prefer Direct Play when supported',
    preferHwAccel: 'Prefer Server Hardware Acceleration (VAAPI/QSV/NVENC)',
    allowSwFallback: 'Auto fallback to software encoding on HW error',
    defaultSubSize: 'Default Subtitle Size',
    maxTranscodeHeight: 'Max Transcode Resolution',
    maxBitrateKbps: 'Max Video Bitrate (kbps)',
    saveBtn: 'Save Settings',
    serverHwTitle: 'Server Hardware Acceleration',
    reprobe: 'Re-probe',
    recommendedStrategy: 'Recommended: ',
    verified: 'Verified',
    unverified: 'Failed',
    encoders: 'Encoders',
    probingServerHw: 'Probing transcoder hardware...',
    browserDecodeTitle: 'Browser Hardware Decoding',
    browserLabel: 'Browser',
    supported: 'Supported',
    unsupported: 'Unsupported',
    hwDecode: 'HW Decode',
    swDecode: 'SW Decode',
    supportedAudio: 'Supported audio',
    probingBrowser: 'Probing browser capabilities...',
    recentJobs: 'Recent Transcode / Remux Jobs',
    accelPrefix: 'Accel',
    fallbackTag: ' (Fallback)',
    cancel: 'Cancel',
    fframesTitle: 'Optional fframes Extension',
    installed: 'Installed',
    optionalOff: 'Optional (Disabled)',
  },
  files: {
    title: 'Media & Folder File Manager',
    desc: 'Browse Emby, Jellyfin, Plex, WebDAV, and Samba libraries as folders with edit/rename/delete, or manage jailed mounted media directories directly.',
    modeServer: 'Library Folders (API)',
    modeLocal: 'Mounted Media Dir',
    noServers: 'No Emby, Jellyfin, Plex, WebDAV, or Samba source connected yet.',
    goAddServer: 'Add Media Server',
    selectServer: 'Server',
    scanLibrary: 'Scan Library',
    scanTriggered: 'Library scan triggered on media server',
    rootLabel: 'Root',
    filterPlaceholder: 'Filter current folder...',
    newFolder: 'New Folder',
    newFolderTitle: 'Create New Folder',
    newFolderPlaceholder: 'Enter folder name',
    rename: 'Rename',
    renameTitle: 'Rename Item',
    move: 'Move',
    moveTitle: 'Move to Folder',
    moveTargetLabel: 'Target folder path (leave empty for root)',
    moveRootOption: '/ (Root)',
    editMeta: 'Edit Metadata',
    editMetaTitle: 'Edit Media Item Metadata',
    metaTitleLabel: 'Title',
    metaYearLabel: 'Year (optional)',
    metaOverviewLabel: 'Overview',
    deleteBtn: 'Delete',
    confirmDeleteTitle: 'Confirm Permanent Deletion',
    confirmDeleteLocalWarn: (p, isDir) =>
      `Permanently delete ${isDir ? 'folder and all contents' : 'file'} "${p}"? This action cannot be undone.`,
    confirmDeleteServerWarn: (title, srv) =>
      `Request server "${srv}" to permanently delete "${title}"? Depending on server policy, underlying media files may also be deleted.`,
    confirmPermanentBtn: 'Permanently Delete',
    cancel: 'Cancel',
    save: 'Save',
    create: 'Create',
    play: 'Play',
    openFolder: 'Open',
    emptyFolder: 'This folder is empty.',
    emptyLocalHint: 'Place video/subtitle files into ./media (or configure SMP_MEDIA_DIR in .env) to manage and play them here.',
    noRoots: 'No mounted media directories detected (check /app/media volume in docker-compose.yml).',
    colName: 'Name',
    colType: 'Type',
    colSize: 'Size',
    colActions: 'Actions',
    kindFolder: 'Folder',
    kindVideo: 'Video',
    kindAudio: 'Audio',
    kindSubtitle: 'Subtitle',
    kindImage: 'Image',
    kindOther: 'File',
    opFailed: 'Operation failed',
    filterCurrentOnly: 'Current Folder',
    filterRecursive: 'Subfolders',
    filterRecursivePlaceholder: 'Search current & subfolders...',
  },
};

const ja: Messages = {
  nav: {
    home: 'ホーム',
    library: 'ライブラリ',
    files: 'ファイル管理',
    studio: 'スタジオ',
    servers: 'サーバー',
    settings: '設定',
    searchPlaceholder: '映画・ドラマを検索...',
    hwAccelBadge: (a) => `${a.toUpperCase()} HW支援`,
    swReadyBadge: 'SW再生対応',
    hwTooltip: 'ハードウェア支援の状態を表示',
    close: '閉じる',
  },
  home: {
    welcomeTitle: 'SmartMediaPlayer へようこそ',
    welcomeDesc:
      '既存の Emby / Jellyfin / Plex / WebDAV / Samba (SMB) に接続し、Direct Play、無劣化 Remux、ハードウェア変換、フォルダ管理、字幕同期再生を快適に楽しめます。',
    connectServer: 'サーバー / WebDAV / SMB を接続',
    openStudio: 'シネマスタジオを開く',
    studioShowcase: 'シネマイントロ・同期キャリブレーション',
    customizeRender: 'カスタム作成 →',
    libraries: 'ライブラリ',
    continueWatching: '視聴を再開',
    recentlyAdded: '最近追加された項目',
    emptyRecent: '表示できるメディアがありません。',
    allMedia: 'すべてのメディア',
    searchPrefix: '検索',
    back: '戻る',
    emptyLibrary: 'このカテゴリにメディアが見つかりません。',
    preparingStream: '再生方式を判定しストリームを準備しています...',
    loadMediaError: 'メディア一覧の読み込みに失敗しました',
    startPlayError: '再生の開始に失敗しました',
  },
  library: {
    sortLabel: '並び替え',
    sortTitle: 'タイトル順',
    sortDateAdded: '追加日時順',
    sortDateModified: '更新日時順',
    sortReleaseDate: '公開年順',
    sortRating: '評価順',
    sortRuntime: '再生時間順',
    sortAsc: '昇順',
    sortDesc: '降順',
    viewGrid: 'ポスター表示',
    viewCompact: 'コンパクト',
    viewDetail: '詳細リスト',
    modifiedAt: '更新',
    addedAt: '追加',
    playNow: '再生',
    openFolder: '開く',
    folderTag: 'フォルダ',
    totalCount: (n) => `${n} 件`,
    showingCount: (shown, total) => `${shown} / 全 ${total} 件を表示`,
    allServers: 'すべてのソース',
    searchPlaceholderScope: (scope) => `「${scope}」内を検索...（スペース区切り対応）`,
    searchScopeCurrent: '現在のフォルダ',
    searchScopeServer: '現在のサーバー',
    searchScopeAll: 'すべてのソース',
    searchBtn: '検索',
    clearSearch: 'クリア',
    searchEmptyHint: (kw, scope) => `「${scope}」内に「${kw}」は見つかりませんでした`,
    trySearchAll: '「すべてのソース」で検索する',
    loadMore: (remaining) => `さらに読み込む（残り ${remaining} 件）`,
    loadingMore: '読み込み中...',
    expandFolders: (total) => `全 ${total} フォルダを表示`,
    collapseFolders: '折りたたむ',
  },
  detail: {
    browseEpisodes: 'エピソード一覧',
    resumePlay: (t) => `続きから再生 (${t})`,
    playNow: '今すぐ再生',
    playFromStart: '最初から再生',
    audioTrack: '音声トラック',
    subtitleTrack: '字幕トラック',
    subtitlesOff: '字幕オフ',
    burnInTag: ' · 焼込み',
    trackLabel: (n) => `トラック #${n}`,
  },
  player: {
    switchingStream: 'ストリームを切替中...',
    buffering: 'バッファリング中...',
    retryTranscode: '変換して再試行 (1080p)',
    back: '戻る',
    nativeError: 'ネイティブ再生に失敗しました。Remux または 1080p 変換へ切り替えてください。',
    shakaError: (c) => `再生エラー (Shaka ${c})`,
    hlsLoadError: (m) => `HLS ストリームの読み込みに失敗: ${m}`,
    noMseError: 'このブラウザは MSE / Shaka Player の HLS 再生に対応していません。',
    switchError: 'ストリーム切替に失敗しました',
    statsTitle: '再生診断情報',
    statsButton: '再生情報',
    deliveryMethod: '配信方式',
    decisionReason: '判定理由',
    serverHwAccel: 'サーバーHW支援',
    browserHwDecode: 'ブラウザHWデコード',
    subtitleMode: '字幕モード',
    subtitles: '字幕',
    subtitleTracks: '字幕トラック',
    subtitlesOff: '字幕オフ',
    burnInBadge: ' · 焼込み',
    subOffset: 'タイミング補正',
    subOffsetReset: 'クリックでリセット',
    subFontSize: '字幕サイズ',
    audio: '音声',
    audioSelect: '音声トラック選択',
    speed: '再生速度',
    normalSpeed: '(標準)',
    quality: '画質',
    qualityMode: '画質 / モード',
    qAuto: '自動 (スマート判定)',
    qRemux: '無劣化 Remux',
    playPause: '再生 / 一時停止 (Space)',
    rewind10: '10秒戻る',
    forward10: '10秒進む',
    mute: 'ミュート (M)',
    pip: 'ピクチャーインピクチャー',
    fullscreen: '全画面 (F)',
    exitFullscreen: '全画面を終了 (F)',
    webFullscreen: 'ブラウザ全画面 (W)',
    exitWebFullscreen: 'ブラウザ全画面を終了 (W)',
    theaterMode: 'シアターモード (T)',
    exitTheaterMode: 'シアターモード終了 (T)',
    playerSettings: '再生設定',
    aspectRatio: '画面サイズ',
    fitContain: '自動フィット',
    fitCover: '画面に合わせる',
    fitFill: '引き伸ばし',
    loopPlay: 'ループ再生 (L)',
    mirrorFlip: '左右反転',
    snapshot: 'スクリーンショット',
    snapshotSaved: 'スクリーンショットを保存しました',
    videoAdjust: '画質調整',
    brightness: '明るさ',
    contrast: 'コントラスト',
    saturation: '彩度',
    resetAdjust: 'リセット',
    shortcutsTitle: 'ショートカット',
    on: 'オン',
    off: 'オフ',
    theaterNowPlaying: 'シアターモードで再生中',
    theaterQuickBar: 'シアター情報・クイック操作',
    endBehavior: '再生終了時の動作',
    endAutoNext: '次の動画へ',
    endReplay: 'リピート再生',
    endReturn: '元の画面に戻る',
    endStay: '終了画面に留まる',
    prevVideo: '前の動画',
    nextVideo: '次の動画',
    replayNow: '最初から再生',
    playbackFinished: '再生が終了しました',
    upNextCountdown: (title, secs) => `${secs} 秒後に次を再生：${title}`,
    playNextNow: '今すぐ次を再生',
    cancelAutoNext: 'キャンセル',
    returnToList: '元の画面へ戻る',
    subDisplayMode: '字幕表示',
    subModeFull: 'すべて表示',
    subModeCompact: '簡潔 (≤4行)',
  },
  carousel: {
    featuredBadge: 'おすすめ',
    resumeBadge: '視聴を再開',
    studioBadge: 'シネマスタジオ',
    localBadge: 'ローカルメディア',
    playNow: '今すぐ再生',
    viewDetails: '詳細を見る',
    openFiles: 'ファイル管理を開く',
    localSlideTitle: 'マウント済みフォルダから直接再生',
    localSlideDesc:
      'フォルダ階層での閲覧・名前変更・移動・削除に対応し、HTTP 206 ストリーミングで滑らかに再生できます。',
    prevSlide: '前へ',
    nextSlide: '次へ',
  },
  studio: {
    badge: 'fframes オプション拡張',
    title: 'シネマイントロ・同期テスト',
    desc: 'コア再生から分離された映像生成拡張です。ホームシアター用オープニング映像や音ズレ・字幕同期チェック映像を生成できます。',
    engineReady: 'fframes エンジン準備完了',
    playbackOnly: '生成済み再生のみ',
    introTitle: 'カスタム・シネマイントロ',
    introSubtitle: '1080p 30fps · 6秒の絞りモーション＋シアター和音',
    mainTitleLabel: 'シアタータイトル',
    mainTitlePlaceholder: '例：マイ・ホームシアター',
    subTitleLabel: 'サブタイトル / 仕様表記',
    subTitlePlaceholder: '例：4K HDR · Direct Play · Intel VAAPI',
    draftLabel: '高速ドラフト (540p・短時間で生成)',
    renderingIntro: 'イントロを生成中...',
    renderAndPlayIntro: '生成して再生',
    syncTitle: '映像・音声・字幕 同期テスト',
    syncSubtitle: '1080p 30fps · 10秒精密バーニア＋WebVTT同期字幕',
    syncFeature1Title: '毎秒 1kHz ピップ音',
    syncFeature1Desc: '1秒〜9秒フレーム同期',
    syncFeature2Title: '±5フレーム目盛り',
    syncFeature2Desc: '33ms単位のズレを視認',
    syncFeature3Title: 'WebVTT 基準字幕',
    syncFeature3Desc: '±0.25秒の補正テスト',
    syncGuidePrefix: 'レーザー針が ',
    syncGuideSuffix:
      ' を通過する瞬間の閃光・1kHz音・字幕の一致を確認し、プレーヤーの「字幕」メニューで微調整できます。',
    playSyncNow: '今すぐ同期テスト再生',
    rerenderSync: 'テスト映像を再生成',
    renderSync: '同期テスト映像を生成',
    renderingSync: '同期テスト映像を生成中...',
    renderedClips: (n) => `生成済みクリップ (${n})`,
    emptyClips: '生成済みクリップはまだありません。上から作成できます。',
    syncTag: '同期テスト',
    introTag: 'シネマイントロ',
    uploadTag: 'カスタム出力',
    vttTag: 'WebVTT 字幕',
    downloadClip: 'MP4 ダウンロード',
    copyLink: 'URL コピー',
    linkCopied: 'コピー済み',
    deleteClip: '削除',
    uploadTitle: 'ローカル短編動画をアップロードしてレンダリング',
    uploadSubtitle: 'PC 内の短編動画（200 MB 以下）をサーバーで H.264/AAC MP4 に変換・任意で 6 秒イントロを結合し、ダウンロード URL を発行します',
    pickFileLabel: 'クリックまたはドラッグして動画を選択',
    pickFileHint: 'MP4 / MOV / MKV / WebM / FLV / TS 対応（最大 200 MB）',
    changeFile: '変更',
    outputResolution: '出力解像度',
    startSecsLabel: '開始秒（任意）',
    durationSecsLabel: '長さ秒（任意）',
    prependIntroLabel: '先頭に 6 秒のカスタムイントロを自動結合',
    uploadAndRenderBtn: 'アップロードして生成',
    uploadingPct: (pct) => `アップロード中 ${pct}%...`,
    renderingUpload: 'サーバーでレンダリング中...',
    uploadSuccessTitle: 'レンダリング完了！すぐダウンロードまたは下で再生・削除できます。',
    downloadUrlLabel: 'ダウンロード URL',
    playRenderedNow: '今すぐ再生',
    uploadFailed: 'アップロード・レンダリングに失敗しました',
    fileTooLarge: 'ファイルサイズが上限（200 MB）を超えています',
    renderIntroFailed: 'イントロの生成に失敗しました',
    renderSyncFailed: '同期テスト映像の生成に失敗しました',
    deleteFailed: '削除に失敗しました',
    templates: [
      { title: 'マイ・ホームシアター', subtitle: '4K HDR  ·  Direct Play  ·  Intel VAAPI' },
      { title: 'HOME CINEMA', subtitle: 'SMARTMEDIAPLAYER  ·  LOSSLESS REMUX' },
      { title: '週末シネマ館', subtitle: '無劣化ダイレクト再生  ·  精密字幕同期' },
    ],
  },
  servers: {
    connectedTitle: '接続済みメディアサーバー',
    emptyServers: 'Emby / Jellyfin / Plex / WebDAV / Samba (SMB) が未登録です。下から追加してください。',
    userPrefix: 'ユーザー',
    tokenAuth: 'トークン認証',
    deleteServer: 'サーバーを削除',
    addTitle: 'メディアサーバーを追加',
    serverUrlLabel: 'サーバー URL',
    displayNameLabel: '表示名（任意）',
    displayNamePlaceholder: '空欄の場合はサーバー名を使用',
    authPassword: 'ユーザー名・パスワード',
    authApiKey: 'API キー',
    username: 'ユーザー名',
    password: 'パスワード',
    apiKeyLabel: 'Emby API キー',
    apiKeyPlaceholder: 'Emby 管理画面 -> API キーで作成',
    jellyfinApiKeyLabel: 'Jellyfin API キー',
    jellyfinApiKeyPlaceholder: 'Jellyfin 管理画面 -> API キーで作成',
    plexPinBtn: 'Plex PIN で認証ログイン',
    plexOpenAuth: (code) => `Plex 認証ページを開く (PIN: ${code})`,
    plexCheckPin: '認証状態を確認',
    plexTokenPlaceholder: 'PIN 認証で自動入力、または X-Plex-Token を入力',
    webdavUrlPlaceholder: 'http://192.168.1.100:5244/dav/Movies',
    smbUrlPlaceholder: 'smb://192.168.1.100/Movies',
    webdavHint: 'Alist / Nextcloud / Synology・QNAP WebDAV に対応。匿名アクセス時はユーザー名・パスワード空欄可。',
    smbHint: 'LAN 内の NAS / Windows SMB2・SMB3 共有に接続します（形式: smb://ホスト/共有名 または サブフォルダ）。ゲスト共有は空欄可。',
    domainLabel: 'ワークグループ / ドメイン（任意）',
    domainPlaceholder: '例：WORKGROUP',
    optionalAuthHint: '（ゲスト時は空欄可）',
    guestAuth: 'ゲスト / 匿名',
    testBtn: '接続テスト',
    saveBtn: 'サーバーを保存',
    testOk: (name, ver, authed) =>
      `接続成功：${name} (v${ver})${authed ? ' · 認証済み' : ' · 到達確認'}`,
    testFailed: '接続に失敗しました',
    savedOk: '認証情報を暗号化してサーバーを保存しました',
    saveFailed: '保存に失敗しました',
    pinSuccess: 'Plex PIN 認証完了。トークンを自動入力しました',
    pinPending: 'ブラウザでの Plex 承認待ちです。完了後に再確認してください',
    pinFailed: 'PIN の確認に失敗しました',
  },
  settings: {
    prefsTitle: '再生・トランスコード設定',
    savedNotice: '保存しました',
    preferDirectPlay: '対応時は Direct Play を優先',
    preferHwAccel: 'サーバー側ハードウェア支援を優先 (VAAPI/QSV/NVENC)',
    allowSwFallback: 'HW 失敗時はソフトウェア変換へ自動フォールバック',
    defaultSubSize: 'デフォルト字幕サイズ',
    maxTranscodeHeight: '最大変換解像度',
    maxBitrateKbps: '最大ビットレート (kbps)',
    saveBtn: '設定を保存',
    serverHwTitle: 'サーバー側ハードウェア支援',
    reprobe: '再検出',
    recommendedStrategy: '推奨方式：',
    verified: '検証済み',
    unverified: '未対応',
    encoders: 'エンコーダ',
    probingServerHw: 'トランスコーダのハードウェアを検出中...',
    browserDecodeTitle: 'ブラウザ側デコード能力',
    browserLabel: 'ブラウザ',
    supported: '対応',
    unsupported: '非対応',
    hwDecode: 'HWデコード',
    swDecode: 'SWデコード',
    supportedAudio: '対応音声',
    probingBrowser: 'ブラウザ能力を検出中...',
    recentJobs: '最近の変換 / Remux ジョブ',
    accelPrefix: '支援',
    fallbackTag: ' (フォールバック)',
    cancel: 'キャンセル',
    fframesTitle: 'fframes オプション拡張',
    installed: '導入済み',
    optionalOff: 'オプション未有効',
  },
  files: {
    title: 'メディア・フォルダ管理',
    desc: 'Emby / Jellyfin / Plex / WebDAV / Samba のライブラリをフォルダ階層で閲覧・編集・削除したり、マウント済みメディアディレクトリを直接管理できます。',
    modeServer: 'ライブラリフォルダ (API)',
    modeLocal: 'マウント済みディレクトリ',
    noServers: '接続済みの Emby / Jellyfin / Plex / WebDAV / Samba がありません。',
    goAddServer: 'サーバーを追加',
    selectServer: 'サーバー選択',
    scanLibrary: 'ライブラリ再スキャン',
    scanTriggered: 'サーバーのライブラリ再スキャンを開始しました',
    rootLabel: 'ルート',
    filterPlaceholder: '現在のフォルダを検索...',
    newFolder: '新規フォルダ',
    newFolderTitle: '新しいフォルダを作成',
    newFolderPlaceholder: 'フォルダ名を入力',
    rename: '名前変更',
    renameTitle: '名前を変更',
    move: '移動',
    moveTitle: 'フォルダへ移動',
    moveTargetLabel: '移動先パス（空欄でルート）',
    moveRootOption: '/ (ルート)',
    editMeta: '情報編集',
    editMetaTitle: 'メタデータを編集',
    metaTitleLabel: 'タイトル',
    metaYearLabel: '公開年（任意）',
    metaOverviewLabel: 'あらすじ',
    deleteBtn: '削除',
    confirmDeleteTitle: '完全削除の確認',
    confirmDeleteLocalWarn: (p, isDir) =>
      `${isDir ? 'フォルダと配下の全ファイル' : 'ファイル'}「${p}」を完全に削除します。この操作は取り消せません。`,
    confirmDeleteServerWarn: (title, srv) =>
      `サーバー「${srv}」から「${title}」を完全に削除します。サーバー設定によっては元ファイルも削除されます。`,
    confirmPermanentBtn: '完全に削除する',
    cancel: 'キャンセル',
    save: '保存',
    create: '作成',
    play: '再生',
    openFolder: '開く',
    emptyFolder: 'このフォルダは空です。',
    emptyLocalHint: 'ホストの ./media（または .env の SMP_MEDIA_DIR）に動画・字幕を配置すると、ここから管理・再生できます。',
    noRoots: 'マウントされたメディアディレクトリが見つかりません（docker-compose.yml の /app/media を確認してください）。',
    colName: '名前',
    colType: '種類',
    colSize: 'サイズ',
    colActions: '操作',
    kindFolder: 'フォルダ',
    kindVideo: '動画',
    kindAudio: '音声',
    kindSubtitle: '字幕',
    kindImage: '画像',
    kindOther: 'ファイル',
    opFailed: '操作に失敗しました',
    filterCurrentOnly: '現在のみ',
    filterRecursive: 'サブフォルダ含む',
    filterRecursivePlaceholder: 'サブフォルダも含めて検索...',
  },
};

export const MESSAGES: Record<Locale, Messages> = { zh, en, ja };
