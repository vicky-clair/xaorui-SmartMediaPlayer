# Optional `fframes-studio` Extension

Isolated `fframes` video-generation tool for SmartMediaPlayer (per `AGENTS.md` Section 15).
Generates two cinema presets:
1. `cinema-intro`: Custom Home Cinema animated title card (1920×1080 @ 30fps) with synthesized cinema swell + shutter chime.
2. `av-sync`: Frame-accurate A/V & Subtitle Sync Calibration test clip (1920×1080 @ 30fps, 10s) with 1kHz/1.5kHz calibration pips on every exact integer second and a matching WebVTT subtitle file.

## CLI Usage

```bash
cd extensions/fframes-studio
cargo run --release -- --preset cinema-intro --title "我的私人影院" --subtitle "4K HDR · Direct Play · VAAPI" inspect
cargo run --release -- --preset cinema-intro strip all -n 8
cargo run --release -- --preset cinema-intro render -o cinema-intro.mp4

cargo run --release -- --preset av-sync inspect
cargo run --release -- --preset av-sync strip all -n 8
cargo run --release -- --preset av-sync render -o av-sync.mp4
```
