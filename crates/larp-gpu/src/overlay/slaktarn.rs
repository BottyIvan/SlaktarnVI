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
#[cfg(test)]
const PAIRS: u32 = 12;
#[cfg(test)]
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
/// The settings menu's (and the launcher's): its panels' gray, white, its soft gray, its pink,
/// and the gray of a switch's track.
const SHADES: [[u8; 3]; 5] = [
    [0x15, 0x16, 0x1C],
    [255, 255, 255],
    [0x9E, 0xA0, 0xA6],
    [0xFF, 0x5C, 0x8A],
    [0x3A, 0x3C, 0x45],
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
/// (`SLAKTARN_VERSION` at build time, else the release's date); also the log's first line.
pub(crate) const VERSION_NAME: &str = match option_env!("SLAKTARN_VERSION") {
    Some(v) => v,
    None => "SLAKTARNVI 2026-12-08.2",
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
    /// The last frames' times in milliseconds, oldest first, as bars.
    Graph(Vec<f32>),
}

/// The box's size: the rates and a few rows (F9's small size), all rows,
/// or all rows with the frame-time graph (`LARP_PANEL_DETAIL=1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Compact,
    Full,
    Detailed,
}

/// The look F3 or F4 last chose (F5's is the small size), 0 full, 1 detailed; unset until then.
static CHOSEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(u8::MAX);

/// The look now: `small` (F5, or F9's small size) the compact box, else the full or the detailed
/// one, as F3 or F4 last chose or, before that, as `LARP_PANEL_DETAIL` asks.
pub(crate) fn look(small: bool) -> Look {
    static DETAIL: OnceLock<bool> = OnceLock::new();
    let detail = *DETAIL.get_or_init(|| {
        std::env::var("LARP_PANEL_DETAIL").is_ok_and(|v| matches!(v.trim(), "1" | "on" | "yes" | "true"))
    });
    match (small, CHOSEN.load(std::sync::atomic::Ordering::Relaxed)) {
        (true, _) => Look::Compact,
        (false, 0) => Look::Full,
        (false, 1) => Look::Detailed,
        _ if detail => Look::Detailed,
        _ => Look::Full,
    }
}

/// F3 or F4 chose the full or the detailed box (the compact one is the small size).
pub(crate) fn choose(look: Look) {
    let v = match look {
        Look::Full => 0,
        Look::Detailed => 1,
        Look::Compact => return,
    };
    CHOSEN.store(v, std::sync::atomic::Ordering::Relaxed);
}

/// A box's key pressed (F3 full, F4 detailed, F5 compact): with no box shown its box shows; with
/// its box shown the box hides; with another shown its box takes the place. Whether a box shows
/// after, and which.
pub(crate) fn pressed(shown: bool, now: Look, key: Look) -> (bool, Look) {
    if !shown {
        (true, key)
    } else if now == key {
        (false, now)
    } else {
        (true, key)
    }
}

/// Dots of the graph's bars, and of the line over them.
const GRAPH: u32 = 30;
/// The graph's top is at least this many milliseconds (a 30 fps frame).
const GRAPH_TOP_MS: f32 = 33.4;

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
    /// The last frames' times in milliseconds, oldest first (the detailed box's graph).
    pub graph: Vec<f32>,
    /// The last minute's frames (from enough of them): the mean time of the slowest hundredth,
    /// of the slowest thousandth, and the longest, in milliseconds.
    pub lows: Option<[f32; 3]>,
}

/// The output's size at the box's last painting (width, height; 0 before).
static OUTPUT: [std::sync::atomic::AtomicU32; 2] = [const { std::sync::atomic::AtomicU32::new(0) }; 2];

/// Pixels to a dot for an output that high: 2 at 1440 lines and at 1080, 3
/// at 2160.
fn scale(height: u32) -> u32 {
    ((height + 360) / 720).max(1)
}

/// The full box's size in dots.
#[cfg(test)]
const fn dots() -> (u32, u32) {
    (
        COLUMNS * CELL.0 + 2 * RIM,
        HEAD + (PAIRS + NOTES) * CELL.1 + RULE + 2 * RIM,
    )
}

/// A box's size in dots for `rows`: as wide as the full one, as high as its rows.
fn dots_for(rows: &[Row]) -> (u32, u32) {
    let high: u32 = rows
        .iter()
        .map(|r| match r {
            Row::Head(..) => HEAD,
            Row::Pair(..) | Row::Note(_) => CELL.1,
            Row::Rule => RULE,
            Row::Graph(_) => CELL.1 + GRAPH + 2,
        })
        .sum();
    // The compact box (no notes) is as wide as its rates' line at three digits each, so that the
    // frame time ends under DISPLAYED; the others are the full width.
    let compact = !rows.iter().any(|r| matches!(r, Row::Note(_)));
    let wide = if compact {
        let pairs = rows
            .iter()
            .filter_map(|r| if let Row::Pair(n, v) = r { Some((n.len() + 1 + v.len()) as u32 * CELL.0 - 1) } else { None })
            .max()
            .unwrap_or(0);
        head_wide("000", "000").max(pairs)
    } else {
        COLUMNS * CELL.0
    };
    (wide + 2 * RIM, high + 2 * RIM)
}

/// Dots of a text `k` times the size: its characters, less the last one's gap.
fn text_wide(text: &str, k: u32) -> u32 {
    (text.len() as u32 * CELL.0).saturating_sub(1) * k
}

/// Dots of the rates' line: the rate made, large, RENDERED, a gap, the rate shown, DISPLAYED.
fn head_wide(rendered: &str, shown: &str) -> u32 {
    text_wide(rendered, 2) + CELL.0 + text_wide(RENDERED, 1) + 2 * CELL.0 + text_wide(shown, 2) + CELL.0 + text_wide(DISPLAYED, 1)
}

/// Shows the box in the corner from the next present on, in place of what
/// is shown there, in `look`.
pub(crate) fn show(figures: &Figures, look: Look) {
    let rows = std::sync::Arc::new(rows_in(figures, look));
    super::show_painted_in_corner(std::sync::Arc::new(move |width, height| {
        OUTPUT[0].store(width, std::sync::atomic::Ordering::Relaxed);
        OUTPUT[1].store(height, std::sync::atomic::Ordering::Relaxed);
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

/// The rows of `f` in `look`: the compact box keeps the rates and the frame's time; the detailed
/// one adds to the full rows the render and output size, the last minute's lows and longest frame,
/// the processor's and the card's clocks, temperatures, power and fan and the card's memory as its
/// driver counts it (each where known, [`super::sensors`]), and the frame-time graph.
pub(crate) fn rows_in(f: &Figures, look: Look) -> Vec<Row> {
    let all = rows(f);
    match look {
        Look::Full => all,
        Look::Compact => all
            .into_iter()
            .filter(|r| match r {
                Row::Head(..) => true,
                Row::Pair(name, _) => name == "FRAME TIME",
                _ => false,
            })
            .collect(),
        Look::Detailed => {
            let output = OUTPUT.each_ref().map(|v| v.load(std::sync::atomic::Ordering::Relaxed));
            let more = detail(f, super::sensors::now(), (output[0], output[1]), crate::dlss::on().then_some(crate::dlss::render_size as fn(i32, i32) -> (i32, i32)));
            let mut rows = Vec::with_capacity(all.len() + 16);
            for row in all {
                let after = match &row {
                    Row::Pair(name, _) => more.iter().filter(|(a, _)| a == name).map(|(_, r)| r.clone()).collect(),
                    _ => Vec::new(),
                };
                if row == Row::Rule {
                    rows.push(Row::Graph(f.graph.clone()));
                }
                rows.push(row);
                rows.extend(after);
            }
            rows
        }
    }
}

/// The detailed box's own rows, each with the full row it goes after.
fn detail(f: &Figures, s: super::sensors::Sensors, (width, height): (u32, u32), render: Option<fn(i32, i32) -> (i32, i32)>) -> Vec<(&'static str, Row)> {
    let pair = |name: &str, value: String| Row::Pair(name.to_owned(), value);
    let mut more = Vec::new();
    if width > 0 && height > 0 {
        let size = match render {
            Some(render) => {
                let (w, h) = render(width as i32, height as i32);
                format!("{w}X{h} TO {width}X{height}")
            }
            None => format!("{width}X{height}"),
        };
        more.push(("FRAME GEN", pair("RESOLUTION", size)));
    }
    let rate_and_ms = |ms: f32| format!("{:.1} FPS {:.1} MS", 1000.0 / ms.max(0.001), ms);
    let lows = |i: usize| f.lows.map_or_else(|| "-".to_owned(), |l| rate_and_ms(l[i]));
    more.push(("FRAME TIME", pair("1% LOW", lows(0))));
    more.push(("FRAME TIME", pair("0.1% LOW", lows(1))));
    more.push(("FRAME TIME", pair("LONGEST", f.lows.map_or_else(|| "-".to_owned(), |l| format!("{:.1} MS", l[2])))));
    if let Some(mhz) = s.cpu_mhz {
        more.push(("CPU", pair("CPU CLOCK", format!("{:.2} GHZ", mhz / 1000.0))));
    }
    if let Some(c) = s.cpu_c {
        more.push(("CPU", pair("CPU TEMP", format!("{c:.0} C"))));
    }
    match (s.gpu_mhz, s.mem_mhz) {
        (Some(core), Some(mem)) => more.push(("GPU", pair("GPU CLOCK", format!("{core:.0} / {mem:.0} MHZ")))),
        (Some(core), None) => more.push(("GPU", pair("GPU CLOCK", format!("{core:.0} MHZ")))),
        _ => {}
    }
    let temps: Vec<String> = [s.edge_c, s.hot_c, s.mem_c].iter().map(|t| t.map_or_else(|| "-".to_owned(), |t| format!("{t:.0}"))).collect();
    if s.edge_c.is_some() || s.hot_c.is_some() {
        more.push(("GPU", pair("GPU TEMP / HOT / MEM", format!("{} C", temps.join(" / ")))));
    }
    match (s.watts, s.cap_watts) {
        (Some(w), Some(cap)) => more.push(("GPU", pair("GPU POWER", format!("{w:.0} / {cap:.0} W")))),
        (Some(w), None) => more.push(("GPU", pair("GPU POWER", format!("{w:.0} W")))),
        _ => {}
    }
    if let Some(rpm) = s.fan_rpm {
        more.push(("GPU", pair("GPU FAN", format!("{rpm:.0} RPM"))));
    }
    if let (Some(used), Some(all)) = (s.vram_used, s.vram_all) {
        let gb = |b: u64| b as f64 / f64::from(1u32 << 30);
        more.push(("VRAM", pair("VRAM CARD", format!("{:.1} / {:.1} GB", gb(used), gb(all)))));
    }
    more
}

/// The rows of `f`, all of them.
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
    let (width, height) = dots_for(rows);
    let mut out = vec![BOX; (width * height) as usize];
    let mut put = |text: &str, x: u32, y: u32, k: u32, colour: u8| {
        put(&mut out, (width, height), RIM, text, (x, y), k, colour);
    };
    let wide = |text: &str, k: u32| (text.len() as u32 * CELL.0).saturating_sub(1) * k;
    let right = |text: &str| (width - RIM).saturating_sub(wide(text, 1)).max(RIM);
    let mut rules = Vec::new();
    let mut graphs = Vec::new();
    let mut y = RIM;
    for row in rows {
        match row {
            Row::Head(rendered, shown) => {
                // On the large digits' foot.
                let foot = y + 2 * GLYPH.1 - GLYPH.1;
                put(rendered, RIM, y, 2, RATE);
                let after = RIM + wide(rendered, 2) + CELL.0;
                put(RENDERED, after, foot, 1, NAME);
                // The rate shown and DISPLAYED end at the right edge, as the values under them.
                let displayed = right(DISPLAYED);
                let fg = (displayed - CELL.0).saturating_sub(wide(shown, 2)).max(after + wide(RENDERED, 1) + 2 * CELL.0);
                put(shown, fg, y, 2, RATE);
                put(DISPLAYED, displayed, foot, 1, NAME);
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
            Row::Graph(times) => {
                let worst = times.iter().copied().fold(0.0f32, f32::max);
                let top = worst.max(GRAPH_TOP_MS);
                put("FRAME TIMES", RIM, y, 1, NAME);
                let most = format!("MAX {worst:.1} MS");
                put(&most, right(&most), y, 1, VALUE);
                // The bars after the text (as the rules): the bars' foot, the times, the top.
                graphs.push((y + CELL.1 + GRAPH, times, top));
                y += CELL.1 + GRAPH + 2;
            }
        }
    }
    for y in rules {
        for x in RIM..width - RIM {
            out[(y * width + x) as usize] = NAME;
        }
    }
    for (base, times, top) in graphs {
        graph_bars(&mut out, width, (RIM, width - RIM), base, times, top);
    }
    out
}

/// The frame-time bars into `out` (`width` dots wide): one a frame, newest on
/// the right, standing on `base`, as high as its time of `top`, in the rates'
/// red over the track's gray; a dotted line at a 60 fps frame's time.
fn graph_bars(out: &mut [u8], width: u32, (left, right): (u32, u32), base: u32, times: &[f32], top: f32) {
    let room = right - left;
    for y in base - GRAPH..base {
        for x in left..right {
            out[(y * width + x) as usize] = BOX;
        }
    }
    let n = times.len().min(room as usize);
    for (i, &ms) in times[times.len() - n..].iter().enumerate() {
        // Spread over the width, the newest at the right edge.
        let x = right - 1 - ((n - 1 - i) as u32 * room) / n.max(1) as u32;
        let tall = ((ms / top).clamp(0.0, 1.0) * GRAPH as f32).round().max(1.0) as u32;
        for y in base - GRAPH..base {
            out[(y * width + x) as usize] = if y >= base - tall { RATE } else { TRACK };
        }
    }
    let sixty = base - ((16.7 / top).clamp(0.0, 1.0) * GRAPH as f32).round() as u32;
    for x in (left..right).step_by(3) {
        if out[(sixty * width + x) as usize] != RATE {
            out[(sixty * width + x) as usize] = NAME;
        }
    }
}

/// The box at `scale` pixels to a dot, [`INSET`] dots from the corner (clear
/// there), as larp's painted pictures are: width, height, RGBA pixels with
/// their opacity. The text and the dots next to it are solid, the rest of
/// the box [`BOX_OPACITY`].
pub(crate) fn painted(rows: &[Row], scale: u32) -> (u32, u32, Vec<[u8; 4]>) {
    painted_dots(&drawn(rows), dots_for(rows), scale)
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

    fn figures() -> Figures {
        Figures {
            rate: 48.0,
            ms: 20.8,
            shown: 96.0,
            thirty: [(55.0, 40.0, 47.5), (110.0, 80.0, 95.0)],
            draws: 9000.0,
            cpu_ms: 6.0,
            busy: 90.0,
            processors: 40.0,
            graph: (0..120).map(|i| if i == 119 { 30.0 } else { 16.0 + (i % 5) as f32 }).collect(),
            lows: Some([26.2, 31.0, 34.8]),
        }
    }

    #[test]
    fn the_detailed_box_adds_lows_sizes_and_the_sensors() {
        let s = super::super::sensors::Sensors {
            gpu_mhz: Some(2570.0),
            mem_mhz: Some(1250.0),
            edge_c: Some(61.0),
            hot_c: Some(74.0),
            mem_c: Some(70.0),
            watts: Some(285.0),
            cap_watts: Some(340.0),
            fan_rpm: Some(1450.0),
            vram_used: Some(8 << 30),
            vram_all: Some(16 << 30),
            cpu_c: Some(68.5),
            cpu_mhz: Some(4500.0),
        };
        let render = |w: i32, h: i32| (w * 2 / 3, h * 2 / 3);
        let more = detail(&figures(), s, (2560, 1440), Some(render));
        let find = |n: &str| more.iter().find_map(|(_, r)| match r {
            Row::Pair(name, v) if name == n => Some(v.clone()),
            _ => None,
        });
        assert_eq!(find("RESOLUTION").as_deref(), Some("1706X960 TO 2560X1440"));
        assert_eq!(find("1% LOW").as_deref(), Some("38.2 FPS 26.2 MS"));
        assert_eq!(find("LONGEST").as_deref(), Some("34.8 MS"));
        assert_eq!(find("GPU TEMP / HOT / MEM").as_deref(), Some("61 / 74 / 70 C"));
        assert_eq!(find("GPU POWER").as_deref(), Some("285 / 340 W"));
        assert_eq!(find("CPU CLOCK").as_deref(), Some("4.50 GHZ"));
        // Each row fits the box: its name, a space and its value in its columns.
        for (_, r) in &more {
            if let Row::Pair(n, v) = r {
                assert!(n.len() + 1 + v.len() <= COLUMNS as usize, "{n} {v}");
            }
        }
        // Unknown sensors (Windows): no rows of theirs, the lows still there.
        let none = detail(&figures(), Default::default(), (0, 0), None);
        let names: Vec<String> = none.iter().filter_map(|(_, r)| if let Row::Pair(n, _) = r { Some(n.clone()) } else { None }).collect();
        assert_eq!(names, ["1% LOW", "0.1% LOW", "LONGEST"]);
    }

    /// `LARP_BOX_PICTURES=<folder> cargo test box_pictures -- --ignored` writes the three looks of
    /// the box and the shader box at 1440 lines (`<name>-<w>x<h>.rgba`).
    #[test]
    #[ignore]
    fn box_pictures() {
        let Some(out) = std::env::var_os("LARP_BOX_PICTURES") else { return };
        let out = std::path::PathBuf::from(out);
        let f = figures();
        // The PC's own sensors, read once before the pictures (the first ask starts the reading).
        let _ = super::super::sensors::now();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        OUTPUT[0].store(2560, std::sync::atomic::Ordering::Relaxed);
        OUTPUT[1].store(1440, std::sync::atomic::Ordering::Relaxed);
        let mut all: Vec<(&str, (u32, u32, Vec<[u8; 4]>))> = [("full", Look::Full), ("compact", Look::Compact), ("detailed", Look::Detailed)]
            .into_iter()
            .map(|(name, look)| (name, painted(&rows_in(&f, look), scale(1440))))
            .collect();
        let (dots, size) = progress("COMPILING SHADERS", 25, 100);
        all.push(("shaders", painted_dots(&dots, size, scale(1440))));
        for (name, (w, h, px)) in all {
            std::fs::write(out.join(format!("{name}-{w}x{h}.rgba")), px.concat()).expect("written");
        }
    }

    #[test]
    fn the_three_sizes_have_their_rows_and_heights() {
        let f = figures();
        let full = rows_in(&f, Look::Full);
        let compact = rows_in(&f, Look::Compact);
        let detailed = rows_in(&f, Look::Detailed);
        assert_eq!(full, super::rows(&f));
        assert_eq!(dots_for(&full).1, dots().1, "the full box as before");
        // Compact: the rates and four rows, nothing else.
        let names: Vec<&str> = compact
            .iter()
            .filter_map(|r| if let Row::Pair(n, _) = r { Some(n.as_str()) } else { None })
            .collect();
        assert_eq!(names, ["FRAME TIME"], "the compact box: the rates and the frame time only");
        assert!(matches!(compact[0], Row::Head(..)) && compact.len() == 2);
        // Detailed: the full rows and the graph before the rule.
        let at = detailed.iter().position(|r| matches!(r, Row::Graph(_))).expect("a graph");
        assert_eq!(detailed[at + 1], Row::Rule);
        // Every full row, in its order, and the detailed box's own after them (the lows at least).
        let mut rest = detailed.iter();
        assert!(full.iter().all(|r| rest.any(|d| d == r)), "the full rows in order");
        assert!(detailed.len() >= full.len() + 1 + 3);
        assert!(detailed.iter().any(|r| matches!(r, Row::Pair(n, _) if n == "1% LOW")));
        let (h_c, h_f, h_d) = (dots_for(&compact).1, dots_for(&full).1, dots_for(&detailed).1);
        assert!(h_c < h_f && h_f < h_d, "{h_c} {h_f} {h_d}");
        assert!(dots_for(&compact).0 < dots().0 && dots_for(&detailed).0 == dots().0, "the compact box is narrower");
        // DISPLAYED and the values under it end in the same column, in every look.
        for rows in [&compact, &full, &detailed] {
            let (w, h) = dots_for(rows);
            let picture = drawn(rows);
            let last = |y0: u32, y1: u32, ink: u8| {
                let mut end = 0;
                for y in y0..y1 {
                    for x in 0..w {
                        if picture[(y * w + x) as usize] == ink {
                            end = end.max(x);
                        }
                    }
                }
                end
            };
            let (head_end, value_end) = (last(RIM, RIM + HEAD, NAME), last(RIM + HEAD, RIM + HEAD + CELL.1, VALUE));
            assert_eq!(head_end, value_end, "{w}x{h}");
        }
        // Wider rates do not widen the compact box.
        let mut big = compact.clone();
        big[0] = Row::Head("120".into(), "240".into());
        assert_eq!(dots_for(&big).0, dots_for(&compact).0);
        // The same look for every size: the box's own shades, the rates in the menu's pink.
        for rows in [&compact, &detailed] {
            let picture = drawn(rows);
            assert!(picture.contains(&RATE) && picture.contains(&VALUE) && picture.contains(&NAME));
            assert!(picture.iter().all(|&d| usize::from(d) < SHADES.len()));
        }
    }

    #[test]
    fn the_graph_has_a_bar_a_frame_newest_on_the_right() {
        let (width, high) = (60u32, 40u32);
        let mut out = vec![BOX; (width * high) as usize];
        let base = 35;
        let times: Vec<f32> = (0..50).map(|i| if i == 49 { 33.4 } else { 8.35 }).collect();
        graph_bars(&mut out, width, (RIM, width - RIM), base, &times, 33.4);
        let col = |x: u32| (base - GRAPH..base).filter(|&y| out[(y * width + x) as usize] == RATE).count() as u32;
        // The newest, a 30 fps frame, as high as the graph, at the right edge.
        assert_eq!(col(width - RIM - 1), GRAPH);
        // An older quarter-height frame a quarter high (rounded).
        assert!((7..=9).contains(&col(width - RIM - 3)), "{}", col(width - RIM - 3));
        // The 60 fps line (16.7 ms of 33.4: half way up) dotted in gray where no bar is.
        let sixty = base - GRAPH / 2;
        assert!((RIM..width - RIM).any(|x| out[(sixty * width + x) as usize] == NAME));
        // F9's small size is the compact box, whatever else is asked.
        assert_eq!(look(true), Look::Compact);
        // Each box's key: shows its box, hides it when it shows, takes another's place.
        assert_eq!(pressed(false, Look::Full, Look::Detailed), (true, Look::Detailed));
        assert_eq!(pressed(true, Look::Detailed, Look::Detailed), (false, Look::Detailed));
        assert_eq!(pressed(true, Look::Full, Look::Compact), (true, Look::Compact));
        assert_eq!(pressed(true, Look::Compact, Look::Full), (true, Look::Full));
        assert_eq!(pressed(true, Look::Compact, Look::Compact), (false, Look::Compact));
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
