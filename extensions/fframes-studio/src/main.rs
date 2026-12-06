use clap::Parser;
use fframes::{MediaDirectory, RenderOptions};
use fframes_studio::{AvSyncCalibrationVideo, CinemaIntroVideo, FONT_DISPLAY};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser, Debug)]
struct StudioArgs {
    /// Preset to render: "cinema-intro" or "av-sync"
    #[arg(long, default_value = "cinema-intro")]
    preset: String,

    /// Custom title text (Chinese or English)
    #[arg(long, default_value = "我的私人影院")]
    title: String,

    /// Custom subtitle text (used by cinema-intro preset)
    #[arg(long, default_value = "4K HDR  ·  Direct Play  ·  Intel VAAPI")]
    subtitle: String,

    /// Path to media directory containing fonts and audio SFX
    #[arg(long, default_value = "media")]
    media_dir: PathBuf,
}

fn main() -> ExitCode {
    let args = fframes::cli::parse::<StudioArgs>();
    let media_dir = match MediaDirectory::read_folder(&args.app.media_dir) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("failed to read media_dir: {e}");
            return ExitCode::FAILURE;
        }
    };
    let media = match media_dir.process_media_source() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("failed to process media assets: {e}");
            return ExitCode::FAILURE;
        }
    };

    let options = RenderOptions {
        media: Some(&media),
        default_font: FONT_DISPLAY,
        ..Default::default()
    };

    match args.app.preset.as_str() {
        "av-sync" => {
            let title = if args.app.title == "我的私人影院" {
                "音画与字幕同步校准  ·  AV SYNC".to_string()
            } else {
                args.app.title.clone()
            };
            let video = AvSyncCalibrationVideo::new(title);
            fframes::cli::new(&video, options)
                .args(args)
                .default_output("av-sync-calibration.mp4")
                .run()
        }
        _ => {
            let video = CinemaIntroVideo::new(args.app.title.clone(), args.app.subtitle.clone());
            fframes::cli::new(&video, options)
                .args(args)
                .default_output("cinema-intro.mp4")
                .run()
        }
    }
}
