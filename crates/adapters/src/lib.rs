//! 统一媒体服务器适配器抽象契约（MediaServerAdapter）及防 SSRF 重定向的 HTTP 客户端构造器。

use async_trait::async_trait;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use smp_core::{
    AdapterCapabilities, AppError, AppResult, Library, MediaItem, MediaItemType, MediaSortBy,
    MediaSource, ServerConnection, ServerInfo, ServerUser, SortOrder, UpdateMediaItemMetadata,
};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthCredentials {
    pub username: Option<String>,
    pub password: Option<String>,
    pub api_key: Option<String>,
    pub access_token: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuthResult {
    pub access_token: String,
    pub user: Option<ServerUser>,
    pub server_info: ServerInfo,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaQuery {
    pub library_id: Option<String>,
    pub parent_id: Option<String>,
    pub search: Option<String>,
    pub start_index: u32,
    pub limit: u32,
    pub resume_only: bool,
    pub latest_only: bool,
    #[serde(default)]
    pub folder_mode: bool,
    #[serde(default)]
    pub sort_by: Option<MediaSortBy>,
    #[serde(default)]
    pub sort_order: Option<SortOrder>,
}

/// 将常见影视/动漫繁体字零开销映射为简体，实现搜索时的简繁互通（O(1) 字符匹配，零额外硬件与内存开销）。
fn fold_trad_char(c: char) -> char {
    match c {
        '愛' => '爱',
        '報' => '报',
        '寶' => '宝',
        '貝' => '贝',
        '備' => '备',
        '編' => '编',
        '變' => '变',
        '標' => '标',
        '表' => '表',
        '別' => '别',
        '賓' => '宾',
        '補' => '补',
        '採' => '采',
        '彩' => '彩',
        '參' => '参',
        '倉' => '仓',
        '層' => '层',
        '產' => '产',
        '長' => '长',
        '場' => '场',
        '廠' => '厂',
        '車' => '车',
        '徹' => '彻',
        '陳' => '陈',
        '稱' => '称',
        '誠' => '诚',
        '程' => '程',
        '遲' => '迟',
        '蟲' => '虫',
        '醜' => '丑',
        '處' => '处',
        '觸' => '触',
        '傳' => '传',
        '創' => '创',
        '詞' => '词',
        '從' => '从',
        '錯' => '错',
        '達' => '达',
        '帶' => '带',
        '單' => '单',
        '擔' => '担',
        '當' => '当',
        '導' => '导',
        '島' => '岛',
        '燈' => '灯',
        '點' => '点',
        '電' => '电',
        '調' => '调',
        '碟' => '碟',
        '動' => '动',
        '獨' => '独',
        '讀' => '读',
        '斷' => '断',
        '隊' => '队',
        '對' => '对',
        '奪' => '夺',
        '惡' => '恶',
        '兒' => '儿',
        '發' => '发',
        '繁' => '繁',
        '飛' => '飞',
        '費' => '费',
        '風' => '风',
        '鳳' => '凤',
        '復' => '复',
        '複' => '复',
        '負' => '负',
        '該' => '该',
        '蓋' => '盖',
        '趕' => '赶',
        '鋼' => '钢',
        '個' => '个',
        '給' => '给',
        '宮' => '宫',
        '構' => '构',
        '購' => '购',
        '顧' => '顾',
        '關' => '关',
        '觀' => '观',
        '館' => '馆',
        '廣' => '广',
        '歸' => '归',
        '國' => '国',
        '過' => '过',
        '漢' => '汉',
        '號' => '号',
        '紅' => '红',
        '後' => '后',
        '護' => '护',
        '華' => '华',
        '畫' => '画',
        '話' => '话',
        '懷' => '怀',
        '壞' => '坏',
        '歡' => '欢',
        '環' => '环',
        '換' => '换',
        '黃' => '黄',
        '會' => '会',
        '繪' => '绘',
        '獲' => '获',
        '機' => '机',
        '積' => '积',
        '極' => '极',
        '輯' => '辑',
        '級' => '级',
        '紀' => '纪',
        '記' => '记',
        '際' => '际',
        '繼' => '继',
        '價' => '价',
        '間' => '间',
        '簡' => '简',
        '見' => '见',
        '劍' => '剑',
        '將' => '将',
        '獎' => '奖',
        '講' => '讲',
        '交' => '交',
        '節' => '节',
        '結' => '结',
        '傑' => '杰',
        '解' => '解',
        '緊' => '紧',
        '進' => '进',
        '驚' => '惊',
        '經' => '经',
        '競' => '竞',
        '鏡' => '镜',
        '舊' => '旧',
        '劇' => '剧',
        '據' => '据',
        '決' => '决',
        '絕' => '绝',
        '軍' => '军',
        '開' => '开',
        '凱' => '凯',
        '課' => '课',
        '藍' => '蓝',
        '樂' => '乐',
        '離' => '离',
        '裡' => '里',
        '歷' => '历',
        '曆' => '历',
        '麗' => '丽',
        '連' => '连',
        '聯' => '联',
        '戀' => '恋',
        '臉' => '脸',
        '練' => '练',
        '兩' => '两',
        '亮' => '亮',
        '療' => '疗',
        '靈' => '灵',
        '領' => '领',
        '劉' => '刘',
        '龍' => '龙',
        '樓' => '楼',
        '錄' => '录',
        '陸' => '陆',
        '綠' => '绿',
        '論' => '论',
        '羅' => '罗',
        '馬' => '马',
        '瑪' => '玛',
        '碼' => '码',
        '買' => '买',
        '賣' => '卖',
        '滿' => '满',
        '漫' => '漫',
        '貓' => '猫',
        '門' => '门',
        '夢' => '梦',
        '滅' => '灭',
        '銘' => '铭',
        '魔' => '魔',
        '難' => '难',
        '腦' => '脑',
        '內' => '内',
        '鳥' => '鸟',
        '盤' => '盘',
        '評' => '评',
        '齊' => '齐',
        '氣' => '气',
        '啟' => '启',
        '強' => '强',
        '橋' => '桥',
        '親' => '亲',
        '輕' => '轻',
        '請' => '请',
        '區' => '区',
        '驅' => '驱',
        '權' => '权',
        '確' => '确',
        '讓' => '让',
        '熱' => '热',
        '認' => '认',
        '榮' => '荣',
        '銳' => '锐',
        '賽' => '赛',
        '殺' => '杀',
        '設' => '设',
        '攝' => '摄',
        '聲' => '声',
        '勝' => '胜',
        '聖' => '圣',
        '師' => '师',
        '時' => '时',
        '實' => '实',
        '識' => '识',
        '視' => '视',
        '試' => '试',
        '釋' => '释',
        '獸' => '兽',
        '書' => '书',
        '術' => '术',
        '樹' => '树',
        '數' => '数',
        '雙' => '双',
        '誰' => '谁',
        '稅' => '税',
        '說' => '说',
        '絲' => '丝',
        '歲' => '岁',
        '孫' => '孙',
        '鎖' => '锁',
        '臺' => '台',
        '態' => '态',
        '談' => '谈',
        '湯' => '汤',
        '體' => '体',
        '條' => '条',
        '鐵' => '铁',
        '聽' => '听',
        '廳' => '厅',
        '統' => '统',
        '頭' => '头',
        '圖' => '图',
        '團' => '团',
        '萬' => '万',
        '網' => '网',
        '衛' => '卫',
        '為' => '为',
        '圍' => '围',
        '維' => '维',
        '偉' => '伟',
        '問' => '问',
        '無' => '无',
        '務' => '务',
        '誤' => '误',
        '戲' => '戏',
        '係' => '系',
        '俠' => '侠',
        '顯' => '显',
        '線' => '线',
        '縣' => '县',
        '現' => '现',
        '鄉' => '乡',
        '響' => '响',
        '項' => '项',
        '蕭' => '萧',
        '寫' => '写',
        '謝' => '谢',
        '興' => '兴',
        '選' => '选',
        '學' => '学',
        '壓' => '压',
        '亞' => '亚',
        '嚴' => '严',
        '言' => '言',
        '演' => '演',
        '驗' => '验',
        '陽' => '阳',
        '養' => '养',
        '樣' => '样',
        '鑰' => '钥',
        '藥' => '药',
        '耀' => '耀',
        '業' => '业',
        '葉' => '叶',
        '頁' => '页',
        '醫' => '医',
        '儀' => '仪',
        '藝' => '艺',
        '億' => '亿',
        '義' => '义',
        '異' => '异',
        '譯' => '译',
        '陰' => '阴',
        '銀' => '银',
        '應' => '应',
        '營' => '营',
        '影' => '影',
        '優' => '优',
        '遊' => '游',
        '與' => '与',
        '語' => '语',
        '預' => '预',
        '園' => '园',
        '員' => '员',
        '圓' => '圆',
        '遠' => '远',
        '願' => '愿',
        '約' => '约',
        '粵' => '粤',
        '雲' => '云',
        '運' => '运',
        '雜' => '杂',
        '暫' => '暂',
        '贊' => '赞',
        '戰' => '战',
        '張' => '张',
        '這' => '这',
        '貞' => '贞',
        '鎮' => '镇',
        '陣' => '阵',
        '爭' => '争',
        '證' => '证',
        '織' => '织',
        '職' => '职',
        '執' => '执',
        '紙' => '纸',
        '製' => '制',
        '質' => '质',
        '鐘' => '钟',
        '終' => '终',
        '種' => '种',
        '眾' => '众',
        '轉' => '转',
        '裝' => '装',
        '準' => '准',
        '資' => '资',
        '總' => '总',
        '組' => '组',
        '鑽' => '钻',
        other => other,
    }
}

pub fn fold_cjk_search_text(input: &str) -> String {
    input.to_lowercase().chars().map(fold_trad_char).collect()
}

/// 将用户输入的搜索词按空白拆分为小写多关键词（支持中英文、`-排除词`、`ext:mkv` 扩展名过滤）。
pub fn split_search_tokens(raw: &str) -> Vec<String> {
    raw.split_whitespace()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty() && s != "-" && s != "ext:")
        .collect()
}

/// 判断搜索词是否包含多词、`-排除词` 或 `ext:` 扩展名筛选（需要本地精准二次过滤）。
pub fn search_requires_client_filter(tokens: &[String]) -> bool {
    tokens.len() > 1
        || tokens
            .iter()
            .any(|t| t.starts_with('-') || t.starts_with("ext:"))
}

/// 挑选最具区分度的正向主关键词（自动跳过 `-排除词` 与 `ext:` 过滤器；非 ASCII 权重 3 > 字母 2 > 数字 1），
/// 避免在多词查询（如 "1982 招新 -预告 ext:mkv"）时优先用高频纯数字词或修饰词查询上游接口。
pub fn primary_search_term(tokens: &[String]) -> &str {
    fn specificity(s: &str) -> usize {
        s.chars()
            .map(|c| {
                if !c.is_ascii() {
                    3
                } else if c.is_ascii_alphabetic() {
                    2
                } else {
                    1
                }
            })
            .sum()
    }
    tokens
        .iter()
        .filter(|t| !t.starts_with('-') && !t.starts_with("ext:"))
        .max_by_key(|t| (specificity(t), t.chars().count()))
        .map(|s| s.as_str())
        .unwrap_or("")
}

/// 为上游媒体服务器（Emby/Jellyfin/Plex）构造主搜索词：
/// 返回 `(folded_primary, raw_primary_if_different)`，默认优先使用简体归一化词命中中文媒体库；
/// 仅当用户输入含繁体字且上游无命中时，调用方可按需用原始繁体词回退查询，日常简体/英文搜索零额外请求。
pub fn upstream_search_terms(tokens: &[String]) -> (String, Option<String>) {
    let raw = primary_search_term(tokens);
    if raw.is_empty() {
        return (String::new(), None);
    }
    let folded: String = raw.chars().map(fold_trad_char).collect();
    if folded == raw {
        (folded, None)
    } else {
        (folded, Some(raw.to_string()))
    }
}

/// 判断给定的一组文本字段（标题、原名、剧集名、路径等）是否命中搜索条件：
/// - 普通词：AND 匹配（忽略大小写 + 简繁互通）；
/// - `-词`：NOT 排除（任意字段命中即剔除）；
/// - `ext:mkv`：按文件扩展名匹配（忽略前导点与大小写）。
pub fn matches_search_tokens(tokens: &[String], fields: &[Option<&str>]) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let folded_fields: Vec<String> = fields
        .iter()
        .filter_map(|f| f.map(fold_cjk_search_text))
        .collect();
    for raw_tok in tokens {
        if let Some(ext_raw) = raw_tok.strip_prefix("ext:") {
            let ext = ext_raw.trim_start_matches('.');
            if ext.is_empty() {
                continue;
            }
            let suffix = format!(".{ext}");
            let matched_ext = folded_fields.iter().any(|field| {
                field.ends_with(&suffix)
                    || field
                        .rsplit_once('.')
                        .map(|(_, e)| e == ext)
                        .unwrap_or(false)
            });
            if !matched_ext {
                return false;
            }
            continue;
        }
        if let Some(neg_raw) = raw_tok.strip_prefix('-') {
            let neg = fold_cjk_search_text(neg_raw);
            if neg.is_empty() {
                continue;
            }
            if folded_fields.iter().any(|field| field.contains(&neg)) {
                return false;
            }
            continue;
        }
        let pos = fold_cjk_search_text(raw_tok);
        if !folded_fields.iter().any(|field| field.contains(&pos)) {
            return false;
        }
    }
    true
}

/// 判断单个 MediaItem 是否命中所有搜索关键词（综合标题、原名、剧集名、文件路径与容器扩展名）。
pub fn media_item_matches_tokens(item: &MediaItem, tokens: &[String]) -> bool {
    let container_hint = item
        .media_sources
        .first()
        .map(|s| format!(".{}", s.container.to_ascii_lowercase()));
    matches_search_tokens(
        tokens,
        &[
            Some(item.title.as_str()),
            item.original_title.as_deref(),
            item.series_name.as_deref(),
            item.file_path.as_deref(),
            container_hint.as_deref(),
        ],
    )
}

/// 对媒体列表执行统一排序（文件夹在 folder_mode 下优先排在前面，文件按指定字段与正/倒序排列）。
pub fn sort_media_items(
    items: &mut [MediaItem],
    sort_by: MediaSortBy,
    order: SortOrder,
    folders_first: bool,
) {
    items.sort_by(|a, b| {
        if folders_first {
            let a_dir = a.item_type == MediaItemType::Folder;
            let b_dir = b.item_type == MediaItemType::Folder;
            if a_dir != b_dir {
                return b_dir.cmp(&a_dir);
            }
        }
        let cmp = match sort_by {
            MediaSortBy::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            MediaSortBy::DateAdded => a
                .date_added
                .or(a.date_modified)
                .cmp(&b.date_added.or(b.date_modified)),
            MediaSortBy::DateModified => a
                .date_modified
                .or(a.date_added)
                .cmp(&b.date_modified.or(b.date_added)),
            MediaSortBy::ReleaseDate => a
                .year
                .unwrap_or(0)
                .cmp(&b.year.unwrap_or(0))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
            MediaSortBy::Rating => a
                .rating
                .unwrap_or(-1.0)
                .total_cmp(&b.rating.unwrap_or(-1.0)),
            MediaSortBy::Runtime => a
                .runtime_secs
                .unwrap_or(0.0)
                .total_cmp(&b.runtime_secs.unwrap_or(0.0)),
        };
        match order {
            SortOrder::Asc => cmp,
            SortOrder::Desc => cmp.reverse(),
        }
    });
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaListPage {
    pub items: Vec<MediaItem>,
    pub total_count: u64,
}

#[derive(Debug, Clone)]
pub struct ResolvedUpstreamStream {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageKind {
    Poster,
    Backdrop,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackReport {
    pub session_id: String,
    pub external_item_id: String,
    pub media_source_id: String,
    pub position_secs: f64,
    pub duration_secs: Option<f64>,
    pub is_paused: bool,
    pub play_method: String,
}

/// Emby / Jellyfin / Plex 适配器的统一接口契约，各厂商实现保持严格隔离。
#[async_trait]
pub trait MediaServerAdapter: Send + Sync {
    fn capabilities(&self) -> AdapterCapabilities;

    async fn validate_connection(&self, base_url: &str) -> AppResult<ServerInfo>;

    async fn authenticate(
        &self,
        base_url: &str,
        client_id: &str,
        creds: &AuthCredentials,
    ) -> AppResult<AuthResult>;

    async fn get_server_info(&self, conn: &ServerConnection) -> AppResult<ServerInfo>;

    async fn get_current_user(&self, conn: &ServerConnection) -> AppResult<Option<ServerUser>>;

    async fn list_libraries(&self, conn: &ServerConnection) -> AppResult<Vec<Library>>;

    async fn list_media_items(
        &self,
        conn: &ServerConnection,
        query: &MediaQuery,
    ) -> AppResult<MediaListPage>;

    async fn get_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
    ) -> AppResult<MediaItem>;

    async fn get_media_sources(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
    ) -> AppResult<Vec<MediaSource>> {
        let item = self.get_media_item(conn, external_item_id).await?;
        Ok(item.media_sources)
    }

    fn resolve_direct_stream(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        source: &MediaSource,
    ) -> AppResult<ResolvedUpstreamStream>;

    fn resolve_subtitle_stream(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        source: &MediaSource,
        stream_index: i32,
    ) -> AppResult<Option<ResolvedUpstreamStream>>;

    fn resolve_image_url(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        kind: ImageKind,
    ) -> AppResult<ResolvedUpstreamStream>;

    async fn report_playback_started(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()>;

    async fn report_playback_progress(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()>;

    async fn report_playback_stopped(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()>;

    async fn update_media_item(
        &self,
        _conn: &ServerConnection,
        _external_item_id: &str,
        _update: &UpdateMediaItemMetadata,
    ) -> AppResult<MediaItem> {
        Err(AppError::BadRequest(
            "this media server adapter does not support metadata editing".into(),
        ))
    }

    async fn delete_media_item(
        &self,
        _conn: &ServerConnection,
        _external_item_id: &str,
    ) -> AppResult<()> {
        Err(AppError::BadRequest(
            "this media server adapter does not support item deletion".into(),
        ))
    }

    async fn refresh_library(
        &self,
        _conn: &ServerConnection,
        _library_id: Option<&str>,
    ) -> AppResult<()> {
        Ok(())
    }
}

/// 从无服务端元数据的文件型媒体源（Samba / WebDAV）的文件名与扩展名推断音视频编码提示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredCodecHint {
    pub video_codec: &'static str,
    pub video_profile: Option<&'static str>,
    pub video_bit_depth: Option<u8>,
    pub audio_codec: &'static str,
}

/// 判断文件扩展名（不含点、大小写无关）是否为受支持的视频容器格式。
pub fn is_supported_video_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4"
            | "mkv"
            | "webm"
            | "mov"
            | "avi"
            | "m4v"
            | "ts"
            | "m2ts"
            | "mts"
            | "flv"
            | "f4v"
            | "wmv"
            | "asf"
            | "rm"
            | "rmvb"
            | "mpg"
            | "mpeg"
            | "vob"
            | "ogv"
            | "3gp"
            | "divx"
    )
}

/// 判断文件名扩展名是否为受支持的视频格式。
pub fn is_supported_video_filename(name: &str) -> bool {
    name.rsplit_once('.')
        .map(|(_, ext)| is_supported_video_extension(ext))
        .unwrap_or(false)
}

/// 根据容器扩展名与文件名常见编码标识（HEVC/x265/Ma10p/Hi10p/AV1/Xvid/AC3/DTS/FLAC）
/// 为 Samba / WebDAV 推断更准确的音视频编码，避免对 AVI/RMVB/WMV 或 Opus/FLAC MKV 做出错误的直播/拷贝决策。
pub fn infer_codecs_from_filename(filename: &str, container: &str) -> InferredCodecHint {
    let cont = container.trim().to_ascii_lowercase();
    let lower = filename.to_ascii_lowercase();

    // 老旧封装容器统一标为 unknown，由服务端混合 VAAPI 直接转码为规范 H.264/AAC HLS
    if matches!(
        cont.as_str(),
        "avi"
            | "wmv"
            | "asf"
            | "rm"
            | "rmvb"
            | "mpg"
            | "mpeg"
            | "vob"
            | "ogv"
            | "ogg"
            | "3gp"
            | "divx"
    ) {
        return InferredCodecHint {
            video_codec: "unknown",
            video_profile: None,
            video_bit_depth: None,
            audio_codec: "unknown",
        };
    }

    if cont == "webm" {
        let vcodec = if lower.contains("av1") || lower.contains("av01") {
            "av1"
        } else if lower.contains("vp8") {
            "vp8"
        } else {
            "vp9"
        };
        return InferredCodecHint {
            video_codec: vcodec,
            video_profile: None,
            video_bit_depth: Some(8),
            audio_codec: "opus",
        };
    }

    let mentions_hevc = lower.contains("hevc")
        || lower.contains("h265")
        || lower.contains("h.265")
        || lower.contains("x265")
        || lower.contains("ma10p");
    let mentions_h264_hi10 = lower.contains("hi10p")
        || lower.contains("hi10")
        || ((lower.contains("10bit") || lower.contains("10-bit"))
            && (lower.contains("x264") || lower.contains("h264") || lower.contains("avc")));
    let mentions_av1 = lower.contains("av1") || lower.contains("av01");
    let mentions_vp9 = lower.contains("vp9");
    let mentions_legacy_v = lower.contains("xvid") || lower.contains("divx");

    let (video_codec, video_profile, video_bit_depth) = if mentions_h264_hi10 {
        ("h264", Some("High 10"), Some(10))
    } else if mentions_hevc {
        let is_10 = lower.contains("10bit") || lower.contains("10-bit") || lower.contains("ma10p");
        (
            "hevc",
            if is_10 { Some("Main 10") } else { Some("Main") },
            Some(if is_10 { 10 } else { 8 }),
        )
    } else if mentions_av1 {
        ("av1", None, Some(8))
    } else if mentions_vp9 {
        ("vp9", None, Some(8))
    } else if mentions_legacy_v {
        ("mpeg4", None, Some(8))
    } else {
        ("h264", None, Some(8))
    };

    // 非 MP4/MOV 容器（MKV/TS/M2TS/FLV）的音频统一标为 unknown，确保 Remux 时转为浏览器通用的 AAC
    let audio_codec = if matches!(cont.as_str(), "mp4" | "m4v" | "mov") {
        if lower.contains("ac3")
            || lower.contains("eac3")
            || lower.contains("dts")
            || lower.contains("truehd")
            || lower.contains("flac")
        {
            "unknown"
        } else {
            "aac"
        }
    } else {
        "unknown"
    };

    InferredCodecHint {
        video_codec,
        video_profile,
        video_bit_depth,
        audio_codec,
    }
}

/// 将上游媒体服务器的 reqwest 网络/超时错误转换为友好、脱敏的应用错误，
/// 避免将包含长查询参数或内部细节的原始 reqwest 错误文本直接暴露给前端（AGENTS.md §16）。
pub fn format_upstream_http_error(
    server_label: &str,
    action: &str,
    err: &reqwest::Error,
) -> AppError {
    if err.is_timeout() {
        AppError::Upstream(format!(
            "{server_label} 响应超时（当前媒体库条目较多或正在后台扫库，请稍后重试，或切换为按名称排序/文件夹模式）"
        ))
    } else if err.is_connect() {
        AppError::Upstream(format!(
            "无法连接到 {server_label}（请确认服务器已开机在线且局域网地址可达）"
        ))
    } else {
        AppError::Upstream(format!("{server_label} {action}失败，请稍后重试"))
    }
}

/// 校验上游媒体服务器路径段 ID（Emby/Jellyfin/Plex item_id / library_id / parent_id），
/// 防止未校验的路径段携带 `..`、`/`、`?`、`#` 穿越访问上游特权接口（CQR-012）。
pub fn validate_upstream_segment_id(raw: &str) -> AppResult<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains("..")
        || trimmed.chars().any(|c| c.is_control())
    {
        return Err(AppError::BadRequest(
            "invalid upstream media identifier".into(),
        ));
    }
    Ok(trimmed)
}

fn allow_loopback_upstream_runtime() -> bool {
    if cfg!(test) {
        return true;
    }
    std::env::var("SMP_ALLOW_LOOPBACK_UPSTREAM")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

/// 校验并过滤 DNS 解析地址列表（GFR-011 / ADR-0006 §3 / CQR-004）：
/// - 对云元数据/未指定地址严格 **fail-all**；
/// - 生产模式（`!allow_loopback`）同样严格阻断解析出的回环地址（`127.0.0.0/8`、`::1`、`::ffff:127.0.0.1`），防 DNS 重定向回环自 SSRF；
/// - 兼容家庭双栈/mDNS 局域网 NAS：自动过滤伴随返回的 IPv6 链路本地地址（`fe80::/10`），仅当过滤后无任何可用地址时拒绝。
pub fn filter_resolved_addrs_with_policy(
    addrs: Vec<std::net::SocketAddr>,
    allow_loopback: bool,
) -> std::io::Result<Vec<std::net::SocketAddr>> {
    if addrs.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "DNS resolution returned no addresses",
        ));
    }
    if addrs
        .iter()
        .any(|a| smp_core::is_cloud_metadata_or_unspecified_ip(a.ip()))
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "DNS resolved to blocked cloud metadata or unspecified IP",
        ));
    }
    if !allow_loopback && addrs.iter().any(|a| smp_core::is_loopback_ip(a.ip())) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "DNS resolved to loopback IP blocked in production mode",
        ));
    }
    let filtered: Vec<std::net::SocketAddr> = addrs
        .into_iter()
        .filter(|a| !smp_core::is_ipv6_link_local(a.ip()))
        .collect();
    if filtered.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "DNS resolved exclusively to blocked link-local IPv6 addresses",
        ));
    }
    Ok(filtered)
}

pub fn filter_resolved_addrs(
    addrs: Vec<std::net::SocketAddr>,
) -> std::io::Result<Vec<std::net::SocketAddr>> {
    filter_resolved_addrs_with_policy(addrs, allow_loopback_upstream_runtime())
}

/// 自定义防 DNS 重绑定解析器（`reqwest::dns::Resolve`，GFR-011 / CQR-004）：
/// 将解析、安全校验与本次建连绑定在同一次解析结果上，避免 TOCTOU 重绑定与生产回环绕过攻击。
#[derive(Debug, Default)]
pub struct SafeDnsResolver;

impl reqwest::dns::Resolve for SafeDnsResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        let allow_loopback = allow_loopback_upstream_runtime();
        Box::pin(async move {
            let clean = host
                .trim_end_matches('.')
                .trim_matches(|c| c == '[' || c == ']')
                .to_ascii_lowercase();
            if clean == "metadata"
                || clean == "metadata.google.internal"
                || clean == "smart-media-transcoder"
                || clean == "smart-media-player"
                || (!allow_loopback && (clean == "localhost" || clean.ends_with(".localhost")))
            {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "blocked internal, loopback, or cloud metadata hostname",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            if let Ok(ip) = clean.parse::<std::net::IpAddr>() {
                let checked = filter_resolved_addrs_with_policy(
                    vec![std::net::SocketAddr::new(ip, 0)],
                    allow_loopback,
                )
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
                let addrs: reqwest::dns::Addrs = Box::new(checked.into_iter());
                return Ok(addrs);
            }
            let resolved: Vec<std::net::SocketAddr> = tokio::net::lookup_host((clean.as_str(), 0))
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?
                .collect();
            let checked = filter_resolved_addrs_with_policy(resolved, allow_loopback)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            let addrs: reqwest::dns::Addrs = Box::new(checked.into_iter());
            Ok(addrs)
        })
    }
}

/// 构造带 SSRF 跳转校验与 `SafeDnsResolver` 防 DNS 重绑定的 reqwest 客户端。
pub fn build_safe_http_client(timeout_secs: u64) -> AppResult<reqwest::Client> {
    let policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= 3 {
            return attempt.error("too many redirects");
        }
        let target = attempt.url().as_str();
        let allow_loopback = allow_loopback_upstream_runtime();
        let blocked = ["smart-media-transcoder", "smart-media-player"];
        if smp_core::validate_upstream_server_url(target, allow_loopback, &blocked).is_err() {
            return attempt.error("redirect target blocked by SSRF policy");
        }
        attempt.follow()
    });

    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(10))
        .dns_resolver(std::sync::Arc::new(SafeDnsResolver))
        .redirect(policy)
        .no_proxy()
        .user_agent("SmartMediaPlayer/0.1.0")
        .build()
        .map_err(|e| AppError::Internal(format!("failed to construct http client: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_keyword_search_matches_title_and_path() {
        let tokens = split_search_tokens("  1982   招新 ");
        assert_eq!(tokens, vec!["1982".to_string(), "招新".to_string()]);
        assert_eq!(primary_search_term(&tokens), "招新");
        assert!(matches_search_tokens(
            &tokens,
            &[
                Some("[2026-09-19][团队招新].mp4"),
                Some("/media/1982直播/clip.mp4")
            ]
        ));
        assert!(!matches_search_tokens(
            &tokens,
            &[Some("2026 团队招新.mp4"), None]
        ));
    }

    #[test]
    fn filename_codec_inference_handles_legacy_and_anime_mkv() {
        assert!(is_supported_video_filename("classic.rmvb"));
        assert!(is_supported_video_filename("old_show.avi"));
        assert!(is_supported_video_filename("clip.wmv"));
        assert!(is_supported_video_filename("dvd.vob"));
        assert!(!is_supported_video_filename("notes.txt"));

        let avi = infer_codecs_from_filename("东京印象2009.avi", "avi");
        assert_eq!(avi.video_codec, "unknown");
        assert_eq!(avi.audio_codec, "unknown");

        let rmvb = infer_codecs_from_filename("movie.rmvb", "rmvb");
        assert_eq!(rmvb.video_codec, "unknown");

        let mkv_hevc = infer_codecs_from_filename("[VCB][Ma10p_1080p][x265_flac].mkv", "mkv");
        assert_eq!(mkv_hevc.video_codec, "hevc");
        assert_eq!(mkv_hevc.video_bit_depth, Some(10));
        assert_eq!(mkv_hevc.audio_codec, "unknown");

        let mkv_hi10 = infer_codecs_from_filename("Anime.[Hi10p][x264_opus].mkv", "mkv");
        assert_eq!(mkv_hi10.video_codec, "h264");
        assert_eq!(mkv_hi10.video_bit_depth, Some(10));
        assert_eq!(mkv_hi10.audio_codec, "unknown");

        let mp4 = infer_codecs_from_filename("Normal.Movie.2025.mp4", "mp4");
        assert_eq!(mp4.video_codec, "h264");
        assert_eq!(mp4.audio_codec, "aac");
    }

    #[test]
    fn filter_resolved_addrs_handles_dual_stack_and_blocks_metadata() {
        use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

        let lan = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 9, 100)), 0);
        let fe80 = SocketAddr::new(IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1)), 0);
        let imds = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)), 0);

        // 双栈局域网 NAS 返回 192.168.x.x + fe80:: 时过滤 fe80:: 保留合法局域网 IP
        let kept = filter_resolved_addrs(vec![fe80, lan]).unwrap();
        assert_eq!(kept, vec![lan]);

        // 混入云元数据 IP 时必须整组 fail-all 拒绝
        assert!(filter_resolved_addrs(vec![lan, imds]).is_err());

        // 仅有链路本地地址或空结果时拒绝
        assert!(filter_resolved_addrs(vec![fe80]).is_err());
        assert!(filter_resolved_addrs(vec![]).is_err());

        // CQR-004: 生产模式（allow_loopback = false）必须拦截 DNS 解析出的回环地址
        let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        assert!(filter_resolved_addrs_with_policy(vec![loopback], false).is_err());
        assert!(filter_resolved_addrs_with_policy(vec![loopback], true).is_ok());

        // CQR-012: 上游路径段 ID 校验
        assert_eq!(validate_upstream_segment_id("abc123").unwrap(), "abc123");
        assert!(validate_upstream_segment_id("../Users/1").is_err());
        assert!(validate_upstream_segment_id("id?admin=1").is_err());
    }

    #[test]
    fn search_supports_exclude_ext_and_cjk_trad_simp_folding() {
        // 1. 简繁互通（搜简体命中繁体标题与路径）
        let t_simp = split_search_tokens("荣耀 复仇");
        assert!(matches_search_tokens(
            &t_simp,
            &[Some("1982【榮耀王者版】"), Some("/media/復仇者聯盟.mkv")]
        ));

        // 2. -排除词
        let t_excl = split_search_tokens("荣耀 -预告 -花絮");
        assert!(search_requires_client_filter(&t_excl));
        assert_eq!(primary_search_term(&t_excl), "荣耀");
        assert!(matches_search_tokens(&t_excl, &[Some("榮耀正片.mp4")]));
        assert!(!matches_search_tokens(&t_excl, &[Some("榮耀預告片.mp4")]));

        // 3. ext: 后缀过滤
        let t_ext = split_search_tokens("荣耀 ext:mkv");
        assert!(search_requires_client_filter(&t_ext));
        assert_eq!(primary_search_term(&t_ext), "荣耀");
        assert!(matches_search_tokens(&t_ext, &[Some("榮耀.MKV")]));
        assert!(!matches_search_tokens(&t_ext, &[Some("榮耀.mp4")]));

        // 4. 仅 ext: 单过滤词
        let t_ext_only = split_search_tokens("ext:rmvb");
        assert!(search_requires_client_filter(&t_ext_only));
        assert_eq!(primary_search_term(&t_ext_only), "");
        assert!(matches_search_tokens(&t_ext_only, &[Some("老片.rmvb")]));
        assert!(!matches_search_tokens(&t_ext_only, &[Some("新片.mp4")]));

        // 5. 上游搜索词繁转简归一化 + 仅繁体时带回退词
        let trad_tokens = split_search_tokens("榮耀 -预告");
        assert_eq!(
            upstream_search_terms(&trad_tokens),
            ("荣耀".to_string(), Some("榮耀".to_string()))
        );
        let simp_tokens = split_search_tokens("荣耀");
        assert_eq!(
            upstream_search_terms(&simp_tokens),
            ("荣耀".to_string(), None)
        );
    }
}
