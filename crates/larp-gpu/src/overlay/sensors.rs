//! The PC's sensors for the detailed stats box: the graphics card's clocks, temperatures, power,
//! fan and memory as its driver counts them, and the processor's temperature and clock. Under
//! Proton they are Linux's (`/sys`, seen as the `Z:` drive); on Windows, or where a file is not
//! there, the figure is unknown and the box leaves its row out.
//!
//! A thread of its own reads them once a second; the box reads what it read last, so a frame
//! never waits for a file.

use std::sync::{Mutex, Once};
use std::time::Duration;

/// The figures last read; `None` where unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sensors {
    /// The card's shader and memory clocks, in MHz.
    pub gpu_mhz: Option<f64>,
    pub mem_mhz: Option<f64>,
    /// The card's edge, hottest spot (junction) and memory, in degrees Celsius.
    pub edge_c: Option<f64>,
    pub hot_c: Option<f64>,
    pub mem_c: Option<f64>,
    /// The card's power and its limit, in watts.
    pub watts: Option<f64>,
    pub cap_watts: Option<f64>,
    /// The card's fan, in turns a minute.
    pub fan_rpm: Option<f64>,
    /// The card's memory in use and in all, as its driver counts it (every program's), in bytes.
    pub vram_used: Option<u64>,
    pub vram_all: Option<u64>,
    /// The processor's temperature (Tctl or its package's) and its cores' mean clock, in MHz.
    pub cpu_c: Option<f64>,
    pub cpu_mhz: Option<f64>,
}

static LAST: Mutex<Sensors> = Mutex::new(Sensors {
    gpu_mhz: None,
    mem_mhz: None,
    edge_c: None,
    hot_c: None,
    mem_c: None,
    watts: None,
    cap_watts: None,
    fan_rpm: None,
    vram_used: None,
    vram_all: None,
    cpu_c: None,
    cpu_mhz: None,
});

/// The figures last read. The first call starts the reading (the box asks only while it shows
/// its detailed look), so the first answer is all unknown.
pub(crate) fn now() -> Sensors {
    static START: Once = Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("sensors".into()).spawn(|| {
            let places = Places::find(ROOT);
            loop {
                let read = places.read();
                *LAST.lock().unwrap_or_else(|e| e.into_inner()) = read;
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    });
    *LAST.lock().unwrap_or_else(|e| e.into_inner())
}

/// Linux's root as Wine shows it.
const ROOT: &str = "Z:\\";

/// Where each figure is read: found once.
#[derive(Debug, Default, PartialEq)]
struct Places {
    /// The card's device folder (`sys/class/drm/cardN/device`) and its hwmon folder.
    card: Option<String>,
    card_hwmon: Option<String>,
    /// The processor's temperature file.
    cpu_temp: Option<String>,
    /// The cores' clock files.
    cpu_clocks: Vec<String>,
}

fn join(dir: &str, name: &str) -> String {
    format!("{}\\{name}", dir.trim_end_matches('\\'))
}

fn text(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|t| t.trim().to_owned())
}

fn number(path: &str) -> Option<f64> {
    text(path)?.parse().ok()
}

fn names(dir: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|d| d.flatten().filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

impl Places {
    /// The figures' files under `root` (Linux's `/`): the card with the most memory of its own
    /// (the game's, not a processor's built-in one), the processor's sensor (AMD's `k10temp`, or
    /// Intel's `coretemp`), and the cores' clocks.
    fn find(root: &str) -> Places {
        let drm = join(root, "sys\\class\\drm");
        let card = names(&drm)
            .into_iter()
            .filter(|n| n.starts_with("card") && n[4..].chars().all(|c| c.is_ascii_digit()) && n.len() > 4)
            .map(|n| join(&join(&drm, &n), "device"))
            .filter_map(|d| number(&join(&d, "mem_info_vram_total")).map(|total| (d, total)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(d, _)| d);
        let card_hwmon = card.as_ref().and_then(|d| {
            let dir = join(d, "hwmon");
            names(&dir).into_iter().find(|n| n.starts_with("hwmon")).map(|n| join(&dir, &n))
        });
        let hwmon = join(root, "sys\\class\\hwmon");
        let cpu_temp = names(&hwmon).into_iter().map(|n| join(&hwmon, &n)).find_map(|d| {
            let name = text(&join(&d, "name"))?;
            matches!(name.as_str(), "k10temp" | "coretemp" | "zenpower").then(|| join(&d, "temp1_input"))
        });
        let cpus = join(root, "sys\\devices\\system\\cpu");
        let cpu_clocks = names(&cpus)
            .into_iter()
            .filter(|n| n.starts_with("cpu") && n.len() > 3 && n[3..].chars().all(|c| c.is_ascii_digit()))
            .map(|n| join(&join(&join(&cpus, &n), "cpufreq"), "scaling_cur_freq"))
            .filter(|p| number(p).is_some())
            .collect();
        Places { card, card_hwmon, cpu_temp, cpu_clocks }
    }

    fn read(&self) -> Sensors {
        let in_hwmon = |file: &str| self.card_hwmon.as_deref().and_then(|d| number(&join(d, file)));
        // Each temperature by its label, as amdgpu names them.
        let labelled = |label: &str, scale: f64| {
            let dir = self.card_hwmon.as_deref()?;
            (1..=8).find_map(|i| {
                (text(&join(dir, &format!("temp{i}_label")))? == label)
                    .then(|| number(&join(dir, &format!("temp{i}_input"))))
                    .flatten()
                    .map(|v| v / scale)
            })
        };
        let clocks: Vec<f64> = self.cpu_clocks.iter().filter_map(|p| number(p)).collect();
        Sensors {
            gpu_mhz: in_hwmon("freq1_input").map(|hz| hz / 1e6),
            mem_mhz: in_hwmon("freq2_input").map(|hz| hz / 1e6),
            edge_c: labelled("edge", 1000.0),
            hot_c: labelled("junction", 1000.0),
            mem_c: labelled("mem", 1000.0),
            watts: in_hwmon("power1_average").or_else(|| in_hwmon("power1_input")).map(|uw| uw / 1e6),
            cap_watts: in_hwmon("power1_cap").map(|uw| uw / 1e6),
            fan_rpm: in_hwmon("fan1_input"),
            vram_used: self.card.as_deref().and_then(|d| number(&join(d, "mem_info_vram_used"))).map(|b| b as u64),
            vram_all: self.card.as_deref().and_then(|d| number(&join(d, "mem_info_vram_total"))).map(|b| b as u64),
            cpu_c: self.cpu_temp.as_deref().and_then(number).map(|m| m / 1000.0),
            cpu_mhz: (!clocks.is_empty()).then(|| clocks.iter().sum::<f64>() / clocks.len() as f64 / 1000.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up `/sys` in a scratch folder: a processor's small card and the game's card, the
    /// processor's sensor and two cores.
    fn fake_root() -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("larp-sensors-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |path: &str, text: &str| {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().expect("a folder")).expect("made");
            std::fs::write(p, text).expect("written");
        };
        put("sys/class/drm/card0/device/mem_info_vram_total", "536870912\n");
        put("sys/class/drm/card0/device/hwmon/hwmon3/freq1_input", "1\n");
        put("sys/class/drm/card1/device/mem_info_vram_total", "17095983104\n");
        put("sys/class/drm/card1/device/mem_info_vram_used", "1414975488\n");
        let gpu = "sys/class/drm/card1/device/hwmon/hwmon2";
        for (file, text) in [
            ("freq1_input", "2570000000"),
            ("freq2_input", "1250000000"),
            ("temp1_label", "edge"),
            ("temp1_input", "61000"),
            ("temp2_label", "junction"),
            ("temp2_input", "74000"),
            ("temp3_label", "mem"),
            ("temp3_input", "70000"),
            ("power1_average", "285000000"),
            ("power1_cap", "340000000"),
            ("fan1_input", "1450"),
        ] {
            put(&format!("{gpu}/{file}"), &format!("{text}\n"));
        }
        put("sys/class/drm/card1-DP-1/status", "connected\n");
        put("sys/class/hwmon/hwmon2/name", "amdgpu\n");
        put("sys/class/hwmon/hwmon4/name", "k10temp\n");
        put("sys/class/hwmon/hwmon4/temp1_input", "68500\n");
        put("sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq", "5000000\n");
        put("sys/devices/system/cpu/cpu1/cpufreq/scaling_cur_freq", "4000000\n");
        put("sys/devices/system/cpu/cpufreq/policy0/scaling_cur_freq", "1\n");
        root
    }

    #[test]
    fn the_games_card_and_the_processor_are_read() {
        let root = fake_root();
        let at = root.to_string_lossy().into_owned();
        let places = Places::find(&at);
        assert!(places.card.as_deref().is_some_and(|c| c.contains("card1")), "{places:?}");
        let s = places.read();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(s.gpu_mhz, Some(2570.0));
        assert_eq!(s.mem_mhz, Some(1250.0));
        assert_eq!((s.edge_c, s.hot_c, s.mem_c), (Some(61.0), Some(74.0), Some(70.0)));
        assert_eq!((s.watts, s.cap_watts), (Some(285.0), Some(340.0)));
        assert_eq!(s.fan_rpm, Some(1450.0));
        assert_eq!((s.vram_used, s.vram_all), (Some(1_414_975_488), Some(17_095_983_104)));
        assert_eq!(s.cpu_c, Some(68.5));
        assert_eq!(s.cpu_mhz, Some(4500.0), "the two cores' mean");
    }

    #[test]
    fn nothing_there_is_nothing_known() {
        let s = Places::find("Q:\\no\\such\\root").read();
        assert_eq!(s, Sensors::default());
    }
}
