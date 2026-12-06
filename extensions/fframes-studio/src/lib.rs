use fframes::{
    animation::Easing, AudioMap, AudioTimestamp::*, AudioTrack, Color, Duration, FFramesContext,
    FontQuery, Frame, Overlap, Scene, Scenes, Svgr, Transform, Video,
};
use std::sync::OnceLock;

const BG_DARK: &str = "#070A11";
const SURFACE: &str = "#111624";
const BORDER_SUBTLE: &str = "#1E293B";
const ACCENT_CYAN: &str = "#38BDF8";
const ACCENT_INDIGO: &str = "#6366F1";
const ACCENT_AMBER: &str = "#F59E0B";
const TEXT_PRIMARY: &str = "#F8FAFC";
const TEXT_MUTED: &str = "#94A3B8";

// Font families provided in extensions/fframes-studio/media/
pub const FONT_DISPLAY: &str = "Droid Sans Fallback";
pub const FONT_MONO: &str = "DejaVu Sans Mono";

// ============================================================================
// Preset 1: Custom Cinema Intro ("自定义影院片头")
// ============================================================================

#[derive(Debug)]
pub struct ApertureRevealScene {
    pub title: String,
    pub subtitle: String,
    fitted_title_size: OnceLock<usize>,
    fitted_sub_size: OnceLock<usize>,
}

impl ApertureRevealScene {
    pub fn new(title: String, subtitle: String) -> Self {
        Self {
            title,
            subtitle,
            fitted_title_size: OnceLock::new(),
            fitted_sub_size: OnceLock::new(),
        }
    }

    fn title_size<'a>(&'a self, frame: &mut Frame, ctx: &FFramesContext<'a, '_>) -> usize {
        *self.fitted_title_size.get_or_init(|| {
            let max_w = 1520usize;
            for &sz in &[112usize, 96, 84, 72, 60] {
                let q = FontQuery {
                    family: FONT_DISPLAY,
                    size: sz,
                    weight: 400,
                    ..Default::default()
                };
                if frame.text_width(ctx, q, &self.title).unwrap_or(0) <= max_w {
                    return sz;
                }
            }
            54
        })
    }

    fn sub_size<'a>(&'a self, frame: &mut Frame, ctx: &FFramesContext<'a, '_>) -> usize {
        *self.fitted_sub_size.get_or_init(|| {
            let max_w = 1480usize;
            for &sz in &[44usize, 38, 34, 30] {
                let q = FontQuery {
                    family: FONT_DISPLAY,
                    size: sz,
                    weight: 400,
                    ..Default::default()
                };
                if frame.text_width(ctx, q, &self.subtitle).unwrap_or(0) <= max_w {
                    return sz;
                }
            }
            28
        })
    }
}

impl Scene for ApertureRevealScene {
    fn duration(&self) -> Duration<'_> {
        Duration::Seconds(3.6)
    }

    fn audio(&self) -> AudioMap<'_> {
        AudioMap::from([AudioTrack::new("shutter_click.wav", Second(0.45)..Eof).gain_db(12.0)])
    }

    fn render_frame<'a>(&'a self, mut frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let bar_w: f32 = frame.animate(&fframes::timeline!(
            at 0.72 => 1.30, animate 0.5_f32 => 320.0_f32, Easing::EaseInOut,
        ));
        let title_sz = self.title_size(&mut frame, ctx);
        let sub_sz = self.sub_size(&mut frame, ctx);

        fframes::svgr!(
            <g>
                // Subtle static cinema projector vignette
                <defs>
                    <radialGradient id="projGlow" cx="50%" cy="38%" r="55%">
                        <stop offset="0%" stop-color="#172554" stop-opacity="0.45" />
                        <stop offset="55%" stop-color="#0B1120" stop-opacity="0.18" />
                        <stop offset="100%" stop-color={BG_DARK} stop-opacity="0.0" />
                    </radialGradient>
                    <linearGradient id="smpAccent" x1="0%" y1="0%" x2="100%" y2="0%">
                        <stop offset="0%" stop-color={ACCENT_CYAN} />
                        <stop offset="100%" stop-color={ACCENT_INDIGO} />
                    </linearGradient>
                </defs>
                <rect x="0" y="0" width="1920" height="1080" fill="url(#projGlow)" />

                // Cinema aperture emblem centered at (960, 390)
                <g transform={Transform::translate(960.0, 390.0)}
                   opacity={frame.animate(fframes::timeline!(
                       at 0.0 => 0.45, animate 0.0 => 1.0, Easing::EaseOut,
                       at 3.25 => 3.6, animate 1.0 => 0.0, Easing::EaseIn,
                   ))}>
                    <g transform={frame.animate(fframes::timeline!(
                        at 0.0, animate Transform::scale(0.90) => Transform::scale(1.0),
                            Easing::Spring { mass: 1.0, stiffness: 165.0, damping: 18.0 },
                    ))}>
                        <circle cx="0" cy="0" r="120" fill={SURFACE} stroke="url(#smpAccent)" stroke-width="5"
                            stroke-dasharray="760"
                            stroke-dashoffset={frame.animate(fframes::timeline!(
                                at 0.05 => 0.95, animate 760.0 => 0.0, Easing::EaseOut,
                            ))} />
                        <g transform={frame.animate(fframes::timeline!(
                            at 0.0 => 3.6, animate Transform::rotate(-12.0) => Transform::rotate(14.0), Easing::EaseOut,
                        ))}>
                            <circle cx="0" cy="0" r="92" fill="none" stroke={ACCENT_CYAN} stroke-opacity="0.40" stroke-width="2" stroke-dasharray="22 14" />
                            <line x1="0" y1="-138" x2="0" y2="-126" stroke={ACCENT_CYAN} stroke-width="3" />
                            <line x1="0" y1="126" x2="0" y2="138" stroke={ACCENT_CYAN} stroke-width="3" />
                            <line x1="-138" y1="0" x2="-126" y2="0" stroke={ACCENT_CYAN} stroke-width="3" />
                            <line x1="126" y1="0" x2="138" y2="0" stroke={ACCENT_CYAN} stroke-width="3" />
                        </g>
                        <g opacity={frame.animate(fframes::timeline!(
                               at 0.40 => 0.65, animate 0.0 => 1.0, Easing::EaseOut,
                           ))}
                           transform={frame.animate(fframes::timeline!(
                               at 0.40, animate Transform::scale(0.84) => Transform::scale(1.0),
                                   Easing::Spring { mass: 1.0, stiffness: 260.0, damping: 22.0 },
                           ))}>
                            <polygon points="-22,-36 48,0 -22,36" fill="url(#smpAccent)" />
                        </g>
                    </g>
                </g>

                // Custom Cinema Title
                <g opacity={frame.animate(fframes::timeline!(
                       at 0.50 => 0.85, animate 0.0 => 1.0, Easing::EaseOut,
                       at 3.25 => 3.6, animate 1.0 => 0.0, Easing::EaseIn,
                   ))}
                   transform={frame.animate(fframes::timeline!(
                       at 0.50, animate Transform::translate(0, 52) => Transform::translate(0, 0),
                           Easing::Spring { mass: 1.0, stiffness: 170.0, damping: 20.0 },
                   ))}>
                    <text x="960" y="655" text-anchor="middle" font-family={FONT_DISPLAY} font-size={title_sz} font-weight="400" fill={TEXT_PRIMARY}>
                        {self.title.as_str()}
                    </text>
                </g>

                // Accent hairline divider
                <rect x={960.0 - bar_w * 0.5} y="692" width={bar_w} height="4" rx="2" fill="url(#smpAccent)"
                    opacity={frame.animate(fframes::timeline!(
                        at 0.72 => 0.95, animate 0.0 => 1.0, Easing::EaseOut,
                        at 3.25 => 3.6, animate 1.0 => 0.0, Easing::EaseIn,
                    ))} />

                // Custom Subtitle
                <g opacity={frame.animate(fframes::timeline!(
                       at 0.62 => 1.0, animate 0.0 => 1.0, Easing::EaseOut,
                       at 3.25 => 3.6, animate 1.0 => 0.0, Easing::EaseIn,
                   ))}
                   transform={frame.animate(fframes::timeline!(
                       at 0.62, animate Transform::translate(0, 34) => Transform::translate(0, 0),
                           Easing::Spring { mass: 1.0, stiffness: 165.0, damping: 20.0 },
                   ))}>
                    <text x="960" y="766" text-anchor="middle" font-family={FONT_DISPLAY} font-size={sub_sz} font-weight="400" fill={TEXT_MUTED}>
                        {self.subtitle.as_str()}
                    </text>
                </g>
            </g>
        )
    }
}

#[derive(Debug)]
pub struct CinemaSpecsScene;

impl Scene for CinemaSpecsScene {
    fn duration(&self) -> Duration<'_> {
        Duration::Seconds(2.8)
    }

    fn overlap(&self) -> Overlap {
        Overlap::Previous(0.4)
    }

    fn render_frame<'a>(&'a self, frame: Frame, _ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        fframes::svgr!(
            <g opacity={frame.animate(fframes::timeline!(
                at 0.0 => 0.40, animate 0.0 => 1.0, Easing::EaseOut,
                at 2.35 => 2.80, animate 1.0 => 0.0, Easing::EaseIn,
            ))}>
                <defs>
                    <linearGradient id="sweepGrad" x1="0%" y1="0%" x2="100%" y2="0%">
                        <stop offset="0%" stop-color={ACCENT_CYAN} stop-opacity="0.0" />
                        <stop offset="50%" stop-color={ACCENT_CYAN} stop-opacity="0.9" />
                        <stop offset="100%" stop-color={ACCENT_INDIGO} stop-opacity="0.0" />
                    </linearGradient>
                </defs>

                <text x="960" y="310" text-anchor="middle" font-family={FONT_MONO} font-size="30" font-weight="700" letter-spacing="6" fill={ACCENT_CYAN}>
                    "NOW PRESENTING  ·  SMARTMEDIAPLAYER"
                </text>

                // Three balanced cinema pillars within 8% safe margins (x=180..1740)
                <g transform={frame.animate(fframes::timeline!(
                    at 0.12, animate Transform::translate(180, 434) => Transform::translate(180, 390),
                        Easing::Spring { mass: 1.0, stiffness: 180.0, damping: 22.0 },
                ))}>
                    <rect x="0" y="0" width="480" height="240" rx="22" fill={SURFACE} stroke={BORDER_SUBTLE} stroke-width="2" />
                    <rect x="36" y="40" width="52" height="5" rx="2.5" fill={ACCENT_CYAN} />
                    <text x="36" y="114" font-family={FONT_DISPLAY} font-size="48" font-weight="400" fill={TEXT_PRIMARY}>"原画直通"</text>
                    <text x="36" y="176" font-family={FONT_MONO} font-size="28" font-weight="700" fill={TEXT_MUTED}>"DIRECT PLAY / REMUX"</text>
                </g>

                <g transform={frame.animate(fframes::timeline!(
                    at 0.22, animate Transform::translate(720, 434) => Transform::translate(720, 390),
                        Easing::Spring { mass: 1.0, stiffness: 180.0, damping: 22.0 },
                ))}>
                    <rect x="0" y="0" width="480" height="240" rx="22" fill={SURFACE} stroke={BORDER_SUBTLE} stroke-width="2" />
                    <rect x="36" y="40" width="52" height="5" rx="2.5" fill={ACCENT_INDIGO} />
                    <text x="36" y="114" font-family={FONT_DISPLAY} font-size="48" font-weight="400" fill={TEXT_PRIMARY}>"硬件加速"</text>
                    <text x="36" y="176" font-family={FONT_MONO} font-size="28" font-weight="700" fill={TEXT_MUTED}>"INTEL VAAPI / GPU"</text>
                </g>

                <g transform={frame.animate(fframes::timeline!(
                    at 0.32, animate Transform::translate(1260, 434) => Transform::translate(1260, 390),
                        Easing::Spring { mass: 1.0, stiffness: 180.0, damping: 22.0 },
                ))}>
                    <rect x="0" y="0" width="480" height="240" rx="22" fill={SURFACE} stroke={BORDER_SUBTLE} stroke-width="2" />
                    <rect x="36" y="40" width="52" height="5" rx="2.5" fill={ACCENT_CYAN} />
                    <text x="36" y="114" font-family={FONT_DISPLAY} font-size="48" font-weight="400" fill={TEXT_PRIMARY}>"精准字幕"</text>
                    <text x="36" y="176" font-family={FONT_MONO} font-size="28" font-weight="700" fill={TEXT_MUTED}>"WEBVTT SYNC + OFFSET"</text>
                </g>

                // Ambient horizon beam
                <rect x="180" y="715" width="1560" height="2" rx="1" fill={BORDER_SUBTLE} />
                <rect x={frame.animate(fframes::timeline!(
                    at 0.35 => 2.50, animate 200.0 => 1480.0, Easing::EaseInOut,
                ))} y="714" width="240" height="4" rx="2" fill="url(#sweepGrad)" />
            </g>
        )
    }
}

pub struct CinemaIntroVideo {
    aperture: ApertureRevealScene,
    specs: CinemaSpecsScene,
}

impl CinemaIntroVideo {
    pub fn new(title: String, subtitle: String) -> Self {
        Self {
            aperture: ApertureRevealScene::new(title, subtitle),
            specs: CinemaSpecsScene,
        }
    }
}

impl Video for CinemaIntroVideo {
    const FPS: usize = 30;
    const WIDTH: usize = 1920;
    const HEIGHT: usize = 1080;
    const BACKGROUND_COLOR: Color = Color::hex(BG_DARK);

    fn duration(&self) -> Duration<'_> {
        Duration::Auto
    }

    fn audio(&self) -> AudioMap<'_> {
        AudioMap::from([
            AudioTrack::new("intro_chord.wav", Second(0.0)..Eof)
                .gain_db(16.0)
                .fade_in(0.4)
                .fade_out(1.0),
        ])
    }

    fn define_scenes(&self) -> Scenes<'_> {
        Scenes::from(vec![
            &self.aperture as &dyn Scene,
            &self.specs as &dyn Scene,
        ])
    }

    fn render_frame<'a>(&'a self, frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        fframes::svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" width={Self::WIDTH} height={Self::HEIGHT}>
                <rect width={Self::WIDTH} height={Self::HEIGHT} fill={BG_DARK} />
                {ctx.render_scenes(&frame)}
            </svg>
        )
    }
}

// ============================================================================
// Preset 2: A/V & Subtitle Sync Calibration Clip ("音画/字幕同步校准测试片")
// ============================================================================

const SYNC_BEATS: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];

pub struct AvSyncCalibrationVideo {
    pub title: String,
}

impl AvSyncCalibrationVideo {
    pub fn new(title: String) -> Self {
        Self { title }
    }
}

impl Video for AvSyncCalibrationVideo {
    const FPS: usize = 30;
    const WIDTH: usize = 1920;
    const HEIGHT: usize = 1080;
    const BACKGROUND_COLOR: Color = Color::hex(BG_DARK);

    fn duration(&self) -> Duration<'_> {
        Duration::Seconds(10.0)
    }

    fn audio(&self) -> AudioMap<'_> {
        let tracks: Vec<AudioTrack<'_>> = SYNC_BEATS
            .iter()
            .map(|&sec| {
                if (sec - 5.0).abs() < 0.01 {
                    AudioTrack::new("sync_accent.wav", Second(sec)..Eof).gain_db(16.0)
                } else {
                    AudioTrack::new("sync_pip.wav", Second(sec)..Eof).gain_db(14.0)
                }
            })
            .collect();
        AudioMap::from(tracks)
    }

    fn render_frame<'a>(&'a self, frame: Frame, _ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let total_frames = frame.index as i32;
        let sec_int = total_frames / 30;
        let sub_frame = total_frames % 30;
        let t = frame.seconds();

        let nearest_beat = t.round().clamp(1.0, 9.0);
        let delta_sec = t - nearest_beat;
        let delta_frames = (delta_sec * 30.0).round() as i32;
        let is_flash = delta_frames == 0 && (1.0..=9.0).contains(&nearest_beat) && t >= 0.9;
        let is_midpoint = (nearest_beat - 5.0).abs() < 0.01;
        let flash_color = if is_midpoint { ACCENT_AMBER } else { ACCENT_CYAN };

        let clamped_delta = delta_sec.clamp(-0.5, 0.5);
        let needle_x = 960.0 + clamped_delta * 1320.0;

        let after_beat = t - t.floor();
        let ripple_active = (1.0..9.5).contains(&t) && after_beat < 0.35;
        let ripple_progress = (after_beat / 0.35).clamp(0.0, 1.0);
        let ripple_r = 26.0 + ripple_progress * 115.0;
        let ripple_opacity = if ripple_active {
            (1.0 - ripple_progress) * 0.85
        } else {
            0.0
        };

        let tc_text = format!(
            "00:00:{:02}:{:02}  |  FRAME {:03}  |  30 FPS",
            sec_int, sub_frame, total_frames
        );
        let beat_badge = if is_flash {
            format!("FLASH #{}  ·  0 ms  (1kHz PIP)", nearest_beat as i32)
        } else {
            format!(
                "DELTA {:+4} ms  ·  BEAT #{}/9",
                (clamped_delta * 1000.0).round() as i32,
                nearest_beat as i32
            )
        };

        let vernier_cells: Vec<Svgr<'a>> = (-5..=5)
            .map(|offset| {
                let x = 960.0 + (offset as f32) * 112.0 - 48.0;
                let active = delta_frames == offset && (0.7..=9.4).contains(&t);
                let is_center = offset == 0;
                let fill = if active && is_center {
                    flash_color
                } else if active {
                    "#0EA5E9"
                } else if is_center {
                    "#1E293B"
                } else {
                    SURFACE
                };
                let txt_fill = if active { "#070A11" } else { TEXT_MUTED };
                let label = if offset == 0 {
                    "0f".to_string()
                } else {
                    format!("{:+}f", offset)
                };
                fframes::svgr!(
                    <g>
                        <rect x={x} y="620" width="96" height="66" rx="12" fill={fill} stroke={if is_center { flash_color } else { BORDER_SUBTLE }} stroke-width={if is_center { "3" } else { "1.5" }} />
                        <text x={x + 48.0} y="663" text-anchor="middle" font-family={FONT_MONO} font-size="28" font-weight="700" fill={txt_fill}>
                            {label}
                        </text>
                    </g>
                )
            })
            .collect();

        let scale_ticks: Vec<Svgr<'a>> = (-5..=5)
            .map(|i| {
                let x = 960.0 + (i as f32) * 132.0;
                let ms = i * 100;
                let label = if ms == 0 {
                    "0 ms".to_string()
                } else {
                    format!("{:+}", ms)
                };
                fframes::svgr!(
                    <g>
                        <line x1={x} y1="365" x2={x} y2={if i == 0 { "475" } else { "435" }} stroke={if i == 0 { flash_color } else { "#334155" }} stroke-width={if i == 0 { "4" } else { "2" }} />
                        <text x={x} y="344" text-anchor="middle" font-family={FONT_MONO} font-size="28" font-weight="700" fill={if i == 0 { TEXT_PRIMARY } else { TEXT_MUTED }}>
                            {label}
                        </text>
                    </g>
                )
            })
            .collect();

        fframes::svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" width={Self::WIDTH} height={Self::HEIGHT}>
                <rect width={Self::WIDTH} height={Self::HEIGHT} fill={BG_DARK} />

                // Header bar
                <text x="150" y="108" font-family={FONT_DISPLAY} font-size="42" font-weight="400" fill={TEXT_PRIMARY}>
                    {self.title.as_str()}
                </text>
                <text x="1770" y="108" text-anchor="end" font-family={FONT_MONO} font-size="32" font-weight="700" fill={ACCENT_CYAN}>
                    {tc_text}
                </text>
                <line x1="150" y1="142" x2="1770" y2="142" stroke={BORDER_SUBTLE} stroke-width="2" />

                // Status pill
                <rect x="640" y="190" width="640" height="68" rx="34" fill={if is_flash { flash_color } else { SURFACE }} stroke={flash_color} stroke-width="2" />
                <text x="960" y="235" text-anchor="middle" font-family={FONT_MONO} font-size="32" font-weight="700" fill={if is_flash { BG_DARK } else { TEXT_PRIMARY }}>
                    {beat_badge}
                </text>

                // Timing gauge track
                <rect x="240" y="388" width="1440" height="64" rx="16" fill={SURFACE} stroke={BORDER_SUBTLE} stroke-width="2" />
                {scale_ticks}

                // Expanding beat ripple on center target
                <circle cx="960" cy="420" r={ripple_r} fill="none" stroke={flash_color} stroke-width="5" opacity={ripple_opacity} />
                <circle cx="960" cy="420" r={if is_flash { "38" } else { "20" }} fill={if is_flash { flash_color } else { SURFACE }} stroke={flash_color} stroke-width="4" />

                // Sweeping laser needle
                <rect x={needle_x - 6.0} y="370" width="12" height="100" rx="6" fill={if is_flash { "#FFFFFF" } else { ACCENT_CYAN }} />

                // 11-Frame Vernier indicator
                <text x="960" y="592" text-anchor="middle" font-family={FONT_DISPLAY} font-size="30" font-weight="400" fill={TEXT_MUTED}>
                    "逐帧游标 (±5 帧 · 每帧 33.3 ms)"
                </text>
                {vernier_cells}

                // Dedicated Subtitle Calibration Zone (pairs with WebVTT track)
                <rect x="240" y="795" width="1440" height="175" rx="20" fill={SURFACE} fill-opacity="0.65" stroke={if is_flash { flash_color } else { BORDER_SUBTLE }} stroke-width={if is_flash { "3" } else { "2" }} stroke-dasharray="14 10" />
                <text x="960" y="842" text-anchor="middle" font-family={FONT_DISPLAY} font-size="30" font-weight="400" fill={TEXT_MUTED}>
                    "字幕同步基准区 · 播放器的 WebVTT 字幕应与整秒闪光及 1kHz 滴声同时出现"
                </text>
            </svg>
        )
    }
}
