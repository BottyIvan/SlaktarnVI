//! SlaktarnVI's numbers panel (`LARP_PANEL_STYLE=slaktarn`), in place of the
//! performance panel's own look ([`super::perf`]), in the output's top left
//! corner: white text on a dark box the picture shows through
//! ([`BOX_OPACITY`]; the text and a dot around it solid), in a font of five
//! by seven dots. The rate the title makes and the rate shown (with frame
//! generation's frames) large; the upscaler, frame generation, the frame's
//! time, the last 30 seconds' high, low and mean of both rates, draws, the
//! frame's CPU and GPU time, the processors' and the card's busy share, the
//! PC's memory and the card's; under a rule, the PC's processor, card and
//! memory. Made from the same counts as the performance panel, at its
//! refresh; F9 shows and hides it as it does that panel.

use std::sync::OnceLock;

/// The style is asked for.
pub(crate) fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("LARP_PANEL_STYLE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("slaktarn"))
    })
}

/// A character's dots, and with the space beside and below it.
const GLYPH: (u32, u32) = (5, 7);
const CELL: (u32, u32) = (6, 10);

/// Characters in a line; the rows below the head: twelve pairs, a rule,
/// three lines of the PC's own.
const COLUMNS: u32 = 36;
const PAIRS: u32 = 12;
const NOTES: u32 = 3;
/// Dots of the head (the rates at twice the size), of the rule, of the rim.
const HEAD: u32 = 2 * CELL.1 + 2;
const RULE: u32 = 5;
const RIM: u32 = 5;
/// Dots between the box and the output's top and left edges.
const INSET: u32 = 4;

/// The colours of a dot: the box, values, names, the rates.
const BOX: u8 = 0;
const VALUE: u8 = 1;
const NAME: u8 = 2;
const RATE: u8 = 3;
/// The progress bar's track.
const TRACK: u8 = 4;
const SHADES: [[u8; 3]; 5] = [
    [15, 15, 18],
    [255, 255, 255],
    [158, 161, 168],
    [242, 66, 61],
    [62, 64, 72],
];

/// The shader box: characters in its line, the bar's dots.
const PROGRESS_COLUMNS: u32 = 40;
const BAR: u32 = 4;
/// The line under the bar, centred.
const PATIENCE: &str = "Be patient please.";
/// Dots between the bar and that line.
const PATIENCE_GAP: u32 = 6;

/// How much of the picture behind the box hides (of 255).
const BOX_OPACITY: u8 = 140;

/// This build's name and version, on the box's last line
/// (`SLAKTARN_VERSION` at build time, else the release's date).
const VERSION_NAME: &str = match option_env!("SLAKTARN_VERSION") {
    Some(v) => v,
    None => "SLAKTARNVI 2026-12-06",
};

/// The names by the two large rates.
const RENDERED: &str = "RENDERED";
const DISPLAYED: &str = "DISPLAYED";

/// A row of the box.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Row {
    /// The rate made and the rate shown.
    Head(String, String),
    Pair(String, String),
    Rule,
    Note(String),
}

/// What the rows are made of, from [`super::perf`]'s sampler.
pub(crate) struct Figures {
    /// The title's rate and frame time over the last second; the rate
    /// shown, with frame generation's frames.
    pub rate: f64,
    pub ms: f64,
    pub shown: f64,
    /// The last 30 seconds' (high, low, mean) of `rate` and of `shown`.
    pub thirty: [(f64, f64, f64); 2],
    /// From the frame line's last second: draws a frame, ms a frame the
    /// submitting side prepared, the card's busy share in percent (NaN
    /// before the first).
    pub draws: f64,
    pub cpu_ms: f64,
    pub busy: f64,
    /// The processors' busy share since the last refresh, in percent.
    pub processors: f64,
}

/// Pixels to a dot for an output that high: 2 at 1440 lines and at 1080, 3
/// at 2160.
fn scale(height: u32) -> u32 {
    ((height + 360) / 720).max(1)
}

/// The box's size in dots.
const fn dots() -> (u32, u32) {
    (
        COLUMNS * CELL.0 + 2 * RIM,
        HEAD + (PAIRS + NOTES) * CELL.1 + RULE + 2 * RIM,
    )
}

/// Shows the box in the corner from the next present on, in place of what
/// is shown there.
pub(crate) fn show(figures: &Figures) {
    let rows = std::sync::Arc::new(rows(figures));
    super::show_painted_in_corner(std::sync::Arc::new(move |_width, height| {
        Some(painted(&rows, scale(height)))
    }));
}

/// Shows the pipelines' progress in the middle of the output (at the middle
/// of its top while larp's menu is there), in the box's style, from the
/// next present on: `title` and `made` of `of`, a bar, and [`PATIENCE`].
pub(crate) fn show_progress(title: &str, made: u64, of: u64) {
    let (picture, size) = progress(title, made, of);
    let picture = std::sync::Arc::new(picture);
    super::show_painted_at_top(std::sync::Arc::new(move |_width, height| {
        Some(painted_dots(&picture, size, scale(height)))
    }));
}

/// The shader box's dots and its size in dots.
fn progress(title: &str, made: u64, of: u64) -> (Vec<u8>, (u32, u32)) {
    let (width, height) = (
        PROGRESS_COLUMNS * CELL.0 + 2 * RIM,
        CELL.1 + BAR + PATIENCE_GAP + CELL.1 + 2 * RIM,
    );
    let mut out = vec![BOX; (width * height) as usize];
    let count = format!("{made} / {of}");
    let wide = (count.len() as u32 * CELL.0).saturating_sub(1);
    let title: String = title
        .chars()
        .take((PROGRESS_COLUMNS as usize).saturating_sub(count.len() + 1))
        .collect();
    put(&mut out, (width, height), RIM, &title, (RIM, RIM), 1, NAME);
    put(
        &mut out,
        (width, height),
        RIM,
        &count,
        ((width - RIM).saturating_sub(wide), RIM),
        1,
        VALUE,
    );
    let (left, right) = (RIM, width - RIM);
    // (Nothing to make: the bar is full.)
    let done = ((right - left) as u64 * made.min(of))
        .checked_div(of)
        .map_or(right - left, |d| d as u32);
    let top = RIM + CELL.1;
    for y in top..top + BAR {
        for x in left..right {
            out[(y * width + x) as usize] = if x - left < done { RATE } else { TRACK };
        }
    }
    let wide = (PATIENCE.chars().count() as u32 * CELL.0).saturating_sub(1);
    put(
        &mut out,
        (width, height),
        RIM,
        PATIENCE,
        ((width - wide) / 2, top + BAR + PATIENCE_GAP),
        1,
        NAME,
    );
    (out, (width, height))
}

/// The rows of `f`.
pub(crate) fn rows(f: &Figures) -> Vec<Row> {
    let gb = |bytes: u64| bytes as f64 / f64::from(1u32 << 30);
    let pair = |name: &str, value: String| Row::Pair(name.to_owned(), value);
    let (pc_used, pc_all) = pc_memory();
    let (used, budget) = crate::host::host()
        .and_then(|h| h.video_memory_groups())
        .map_or((0, 0), |g| (g[0][1], g[0][0]));
    let gpu_ms = if f.busy.is_nan() {
        0.0
    } else {
        f.ms * f.busy / 100.0
    };
    let busy = if f.busy.is_nan() {
        "-".to_owned()
    } else {
        format!("{:.0}%", f.busy)
    };
    let mut rows = vec![
        Row::Head(format!("{:.0}", f.rate), format!("{:.0}", f.shown)),
        pair("UPSCALER", upscaler()),
        pair("FRAME GEN", frame_generation()),
        pair("FRAME TIME", format!("{:.1} MS", f.ms)),
        // Rendered / displayed.
        pair(
            "30 S HIGH",
            format!("{:.1} / {:.1}", f.thirty[0].0, f.thirty[1].0),
        ),
        pair(
            "30 S LOW",
            format!("{:.1} / {:.1}", f.thirty[0].1, f.thirty[1].1),
        ),
        pair(
            "30 S AVG",
            format!("{:.1} / {:.1}", f.thirty[0].2, f.thirty[1].2),
        ),
        pair("DRAWS", format!("{:.0} / FRAME", f.draws)),
        pair(
            "FRAME CPU / GPU",
            format!("{:.1} / {:.1} MS", f.cpu_ms, gpu_ms),
        ),
        pair("CPU", format!("{:.0}%", f.processors)),
        pair("GPU", busy),
        pair(
            "RAM",
            format!(
                "{:.1} GB - {:.1} / {:.0} GB",
                gb(crate::host::private_resident()),
                gb(pc_used),
                gb(pc_all)
            ),
        ),
        pair("VRAM", format!("{:.1} / {:.1} GB", gb(used), gb(budget))),
        Row::Rule,
    ];
    rows.extend(pc().iter().cloned().map(Row::Note));
    rows
}

/// The upscaler, short: FSR by its version and the render scale's preset
/// ("FSR 3.1 QUALITY"), DLSS, or the title's own.
fn upscaler() -> String {
    let preset = preset(crate::dlss::taken_scale());
    match crate::dlss::upscaler() {
        crate::dlss::FSR => {
            let version = crate::fsr::version(crate::ffx::Library::Amd).unwrap_or_default();
            let version: String = version
                .split(['.', ' '])
                .filter(|p| !p.is_empty())
                .take(2)
                .collect::<Vec<_>>()
                .join(".");
            format!("FSR {version} {preset}")
        }
        crate::dlss::DLSS => format!("DLSS {preset}"),
        crate::dlss::DITTO => format!("DITTOSR {preset}"),
        _ => "THE TITLES OWN".into(),
    }
}

/// FidelityFX's name for a render scale (render size over output size).
fn preset(scale: Option<f32>) -> String {
    let Some(scale) = scale.map(f64::from) else {
        return String::new();
    };
    let named = [
        (1.0, "NATIVE AA"),
        (1.0 / 1.3, "ULTRA QUALITY"),
        (1.0 / 1.5, "QUALITY"),
        (1.0 / 1.7, "BALANCED"),
        (0.5, "PERFORMANCE"),
        (1.0 / 3.0, "ULTRA PERF"),
    ];
    named
        .iter()
        .find(|(s, _)| (s - scale).abs() < 0.02)
        .map_or_else(|| format!("{scale:.2}X"), |(_, name)| (*name).to_owned())
}

/// The frame generation that runs, with its count ("FSR 2X", "MVFG 4X").
fn frame_generation() -> String {
    match (crate::dlssfg::running(), crate::dlssfg::generated_each()) {
        (Some(generator), n) if n != 0 => {
            format!("{} {}X", generator.name().to_ascii_uppercase(), n + 1)
        }
        _ => "OFF".into(),
    }
}

/// The share of all processors busy since the last call, in percent.
pub(crate) fn processors_busy(last: &mut [u64; 2]) -> f64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: plain data the call fills in.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return 0.0;
    }
    let of = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    // (The kernel's time holds the idle time.)
    let now = [of(idle), of(kernel) + of(user)];
    let (was, all) = (
        now[0].saturating_sub(last[0]),
        now[1].saturating_sub(last[1]),
    );
    *last = now;
    if all == 0 {
        0.0
    } else {
        100.0 * (1.0 - was as f64 / all as f64).clamp(0.0, 1.0)
    }
}

/// The PC's memory in use and in all, in bytes.
fn pc_memory() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    unsafe { GlobalMemoryStatusEx(&mut m) };
    (
        m.ullTotalPhys.saturating_sub(m.ullAvailPhys),
        m.ullTotalPhys,
    )
}

/// The PC's own lines: its processor, its card, its memory and this build.
fn pc() -> &'static [String; 3] {
    static PC: OnceLock<[String; 3]> = OnceLock::new();
    PC.get_or_init(|| {
        use windows::Win32::Graphics::Dxgi::{
            CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4,
        };
        use windows_sys::Win32::System::Registry::{
            HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
        };
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let mut name = [0u16; 128];
        let mut bytes = size_of_val(&name) as u32;
        // SAFETY: NUL-terminated names and a buffer of `bytes` bytes.
        let read = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                wide("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0").as_ptr(),
                wide("ProcessorNameString").as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                name.as_mut_ptr().cast(),
                &mut bytes,
            )
        } == 0;
        let tidy = |s: String| {
            s.trim_end_matches('\0')
                .split(" (")
                .next()
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let processor = if read {
            tidy(String::from_utf16_lossy(&name))
        } else {
            String::new()
        };
        let card = crate::host::host()
            .and_then(|host| {
                // SAFETY: plain DXGI queries.
                unsafe {
                    CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
                        .and_then(|f| {
                            f.EnumAdapterByLuid::<IDXGIAdapter1>(host.device.GetAdapterLuid())
                        })
                        .and_then(|a| a.GetDesc1())
                        .ok()
                }
            })
            .map_or(String::new(), |d| {
                tidy(String::from_utf16_lossy(&d.Description))
            });
        let (_, all) = pc_memory();
        let gb = (all as f64 / f64::from(1u32 << 30)).round();
        let fit = |s: String| s.chars().take(COLUMNS as usize).collect::<String>();
        [
            fit(processor),
            fit(card),
            fit(format!("{gb:.0} GB RAM - {VERSION_NAME}")),
        ]
    })
}

/// The box's dots, a colour of [`SHADES`] each.
fn drawn(rows: &[Row]) -> Vec<u8> {
    let (width, height) = dots();
    let mut out = vec![BOX; (width * height) as usize];
    let mut put = |text: &str, x: u32, y: u32, k: u32, colour: u8| {
        put(&mut out, (width, height), RIM, text, (x, y), k, colour);
    };
    let wide = |text: &str, k: u32| (text.len() as u32 * CELL.0).saturating_sub(1) * k;
    let right = |text: &str| (width - RIM).saturating_sub(wide(text, 1)).max(RIM);
    let mut rules = Vec::new();
    let mut y = RIM;
    for row in rows {
        match row {
            Row::Head(rendered, shown) => {
                // On the large digits' foot.
                let foot = y + 2 * GLYPH.1 - GLYPH.1;
                put(rendered, RIM, y, 2, RATE);
                let after = RIM + wide(rendered, 2) + CELL.0;
                put(RENDERED, after, foot, 1, NAME);
                let fg = after + wide(RENDERED, 1) + 2 * CELL.0;
                put(shown, fg, y, 2, RATE);
                put(DISPLAYED, fg + wide(shown, 2) + CELL.0, foot, 1, NAME);
                y += HEAD;
            }
            Row::Pair(name, value) => {
                put(name, RIM, y, 1, NAME);
                put(value, right(value), y, 1, VALUE);
                y += CELL.1;
            }
            Row::Rule => {
                rules.push(y + 1);
                y += RULE;
            }
            Row::Note(text) => {
                put(text, RIM, y, 1, NAME);
                y += CELL.1;
            }
        }
    }
    for y in rules {
        for x in RIM..width - RIM {
            out[(y * width + x) as usize] = NAME;
        }
    }
    out
}

/// The box at `scale` pixels to a dot, [`INSET`] dots from the corner (clear
/// there), as larp's painted pictures are: width, height, RGBA pixels with
/// their opacity. The text and the dots next to it are solid, the rest of
/// the box [`BOX_OPACITY`].
pub(crate) fn painted(rows: &[Row], scale: u32) -> (u32, u32, Vec<[u8; 4]>) {
    painted_dots(&drawn(rows), dots(), scale)
}

/// A box's dots (`width` by `height`) as [`painted`] gives them.
fn painted_dots(
    picture: &[u8],
    (width, height): (u32, u32),
    scale: u32,
) -> (u32, u32, Vec<[u8; 4]>) {
    let ink = |x: i64, y: i64| {
        x >= 0
            && y >= 0
            && x < i64::from(width)
            && y < i64::from(height)
            && matches!(
                picture[(y as u32 * width + x as u32) as usize],
                VALUE | NAME
            )
    };
    let (out_w, out_h) = ((width + INSET) * scale, (height + INSET) * scale);
    let mut out = vec![[0u8; 4]; (out_w * out_h) as usize];
    for y in 0..height {
        for x in 0..width {
            let dot = picture[(y * width + x) as usize];
            let (xi, yi) = (i64::from(x), i64::from(y));
            // The bar's track is the box's own, see-through.
            let solid = (dot != BOX && dot != TRACK)
                || (-1..=1).any(|dy| (-1..=1).any(|dx| ink(xi + dx, yi + dy)));
            let [r, g, b] = SHADES[usize::from(dot)];
            let colour = [r, g, b, if solid { 255 } else { BOX_OPACITY }];
            for py in (y + INSET) * scale..(y + INSET + 1) * scale {
                let row = (py * out_w) as usize;
                let x0 = ((x + INSET) * scale) as usize;
                out[row + x0..row + x0 + scale as usize].fill(colour);
            }
        }
    }
    (out_w, out_h, out)
}

/// Seven rows of five dots, the leftmost the highest bit.
#[rustfmt::skip]
const fn glyph(c: u8) -> [u8; 7] {
    match c {
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00010, 0b00100, 0b00100, 0b00100],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        b'A' => [0b00100, 0b01010, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01111, 0b10000, 0b10000, 0b10011, 0b10001, 0b10001, 0b01111],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'-' => [0, 0, 0, 0b11111, 0, 0, 0],
        b'%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        b':' => [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
        b'+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        b',' => [0, 0, 0, 0, 0b01100, 0b00100, 0b01000],
        b';' => [0, 0b01100, 0b01100, 0, 0b01100, 0b00100, 0b01000],
        b'\'' => [0b00100, 0b00100, 0b01000, 0, 0, 0, 0],
        b'`' => [0b01000, 0b00100, 0b00010, 0, 0, 0, 0],
        b'"' => [0b01010, 0b01010, 0b01010, 0, 0, 0, 0],
        b'~' => [0, 0, 0b01000, 0b10101, 0b00010, 0, 0],
        b'(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        b')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        b'[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        b']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        b'<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        b'>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        b'=' => [0, 0, 0b11111, 0, 0b11111, 0, 0],
        b'\\' => [0b10000, 0b01000, 0b01000, 0b00100, 0b00010, 0b00010, 0b00001],
        b'|' => [0b00100, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0b00100],
        b'&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        b'*' => [0, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0],
        b'!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        b'?' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0, 0b00100],
        b'#' => [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010],
        b'_' => [0, 0, 0, 0, 0, 0, 0b11111],
        b' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

/// A character's picture, the few key names need beyond [`glyph`]'s too: the
/// arrows and the letters of Nordic and German keyboards. Others are a box.
#[rustfmt::skip]
const fn letter(c: char) -> [u8; 7] {
    match c {
        '\u{2190}' => [0, 0b00100, 0b01000, 0b11111, 0b01000, 0b00100, 0],
        '\u{2192}' => [0, 0b00100, 0b00010, 0b11111, 0b00010, 0b00100, 0],
        '\u{2191}' => [0b00100, 0b01110, 0b10101, 0b00100, 0b00100, 0b00100, 0b00100],
        '\u{2193}' => [0b00100, 0b00100, 0b00100, 0b00100, 0b10101, 0b01110, 0b00100],
        '\u{C5}' | '\u{E5}' => [0b00100, 0, 0b01110, 0b10001, 0b11111, 0b10001, 0b10001],
        '\u{C4}' | '\u{E4}' => [0b01010, 0, 0b01110, 0b10001, 0b11111, 0b10001, 0b10001],
        '\u{D6}' | '\u{F6}' => [0b01010, 0, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
        '\u{DC}' | '\u{FC}' => [0b01010, 0, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        c if c.is_ascii() => glyph((c as u8).to_ascii_uppercase()),
        _ => glyph(0),
    }
}

/// Puts `text` into a box's `out` (`width` by `height` dots, a colour of
/// [`SHADES`] each) from dot (`x`, `y`) on, `k` dots to a glyph's dot; what
/// would reach into the rim on the right or past the foot is left out.
fn put(
    out: &mut [u8],
    (width, height): (u32, u32),
    rim: u32,
    text: &str,
    (x, y): (u32, u32),
    k: u32,
    colour: u8,
) {
    for (i, c) in text.chars().enumerate() {
        for (gy, bits) in letter(c).iter().enumerate() {
            for gx in 0..GLYPH.0 {
                if (bits >> (GLYPH.0 - 1 - gx)) & 1 == 0 {
                    continue;
                }
                for (dx, dy) in (0..k).flat_map(|dx| (0..k).map(move |dy| (dx, dy))) {
                    let (px, py) = (
                        x + (i as u32 * CELL.0 + gx) * k + dx,
                        y + gy as u32 * k + dy,
                    );
                    if px < width - rim && py < height {
                        out[(py * width + px) as usize] = colour;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Row> {
        let mut rows = vec![Row::Head("48".into(), "96".into())];
        rows.extend((0..PAIRS).map(|i| Row::Pair(format!("NAME {i}"), "1.0 FPS".into())));
        rows.push(Row::Rule);
        rows.extend((0..NOTES).map(|_| Row::Note("a processor".into())));
        rows
    }

    #[test]
    fn the_rows_fill_the_box_to_its_rim() {
        let picture = drawn(&rows());
        let (width, height) = dots();
        // Ink in the last note's line, none in the rim below it.
        let last = height - RIM - CELL.1;
        assert!(
            (last..last + GLYPH.1)
                .any(|y| (0..width).any(|x| picture[(y * width + x) as usize] != BOX))
        );
        assert!(
            (height - RIM..height)
                .all(|y| (0..width).all(|x| picture[(y * width + x) as usize] == BOX))
        );
        // The rates in their colour, at twice the size.
        assert!(picture.iter().any(|&d| d == RATE));
    }

    #[test]
    fn the_box_shows_the_picture_through_and_the_corner_is_clear() {
        let scale = 2;
        let (w, h, pixels) = painted(&rows(), scale);
        let (width, height) = dots();
        assert_eq!((w, h), ((width + INSET) * scale, (height + INSET) * scale));
        assert_eq!(pixels.len(), (w * h) as usize);
        // Clear before the box; the box's own dots see-through or solid.
        assert_eq!(pixels[0][3], 0);
        let at = |x: u32, y: u32| pixels[(y * w + x) as usize];
        let inside = at((INSET + 1) * scale, (height + INSET - 1) * scale);
        assert_eq!(inside[3], BOX_OPACITY);
        assert!(
            pixels
                .iter()
                .any(|p| p[3] == 255 && p[..3] == SHADES[usize::from(VALUE)])
        );
    }

    #[test]
    fn the_shader_box_fills_its_bar_by_what_is_made() {
        let (picture, (width, height)) = progress("COMPILING SHADERS", 25, 100);
        let y = RIM + CELL.1;
        let row = &picture[(y * width) as usize..((y + 1) * width) as usize];
        let done = row.iter().filter(|&&d| d == RATE).count() as u32;
        assert_eq!(done, (width - 2 * RIM) / 4);
        assert_eq!(
            row.iter().filter(|&&d| d == TRACK).count() as u32,
            width - 2 * RIM - done
        );
        assert!(picture.iter().any(|&d| d == VALUE) && picture.iter().any(|&d| d == NAME));
        let (w, h, pixels) = painted_dots(&picture, (width, height), 2);
        assert_eq!(pixels.len(), (w * h) as usize);
        // "Be patient please." centred under the bar: as much box left of
        // its ink as right of it (a dot apart at most), and in the names' grey.
        let line = top_of_patience();
        let inked: Vec<u32> = (line..line + GLYPH.1)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .filter(|&(x, y)| picture[(y * width + x) as usize] == NAME)
            .map(|(x, _)| x)
            .collect();
        // Its letters' cells (the B inks its first column; the full stop only
        // the middle of its own) are as far from the left rim as the right.
        let (first, last) = (*inked.iter().min().unwrap(), *inked.iter().max().unwrap());
        let cells = PATIENCE.chars().count() as u32 * CELL.0 - 1;
        assert!(first.abs_diff(width - (first + cells)) <= 1, "{first} {cells} {width}");
        assert!(last >= first + cells - CELL.0, "the whole line is there: {first} {last}");
        // Nothing made yet: no bar; all of it: all bar.
        assert!(!progress("X", 0, 9).0.contains(&RATE));
        assert!(!progress("X", 9, 9).0.contains(&TRACK));
    }

    fn top_of_patience() -> u32 {
        RIM + CELL.1 + BAR + PATIENCE_GAP
    }

    #[test]
    fn a_dot_is_two_pixels_at_1440_and_three_at_2160() {
        assert_eq!(scale(1440), 2);
        assert_eq!(scale(1080), 2);
        assert_eq!(scale(2160), 3);
        assert_eq!(scale(400), 1);
    }

    #[test]
    fn render_scales_are_named_as_fidelityfx_names_them() {
        assert_eq!(preset(Some(0.6667)), "QUALITY");
        assert_eq!(preset(Some(0.5)), "PERFORMANCE");
        assert_eq!(preset(Some(1.0)), "NATIVE AA");
        assert_eq!(preset(Some(0.8)), "0.80X");
        assert_eq!(preset(None), "");
    }
}
