//! Diagnostics: switches that change while the title runs, so that one run
//! measures both sides in the same scene. `VICTORY_AB=<seconds>,<switch>[,<switch>..]`:
//! every so many seconds, at a present, the next phase begins; switch number
//! n is on in the phases whose number has bit n, so that all combinations
//! come one after another, again and again. Each phase's frame times are
//! logged at its end (the frames of its first second left out). A switch
//! named here does not go by its own variable any more, but for one whose
//! variable also leaves code out of the translations ([`TRANSLATED`]): set
//! to 0, both its sides would be the same, so it is left out of the A/B
//! (with a warning).

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

struct Asked {
    seconds: f64,
    switches: Vec<String>,
}

/// Switches whose variable the translator reads too: set to 0, the code the
/// switch turns on or off is not in the translations at all.
const TRANSLATED: &[&str] = &["VICTORY_WALK_CYCLES"];

/// Switches whose code is in the translations only with their variable set
/// and not 0 (the translator reads it too): without, it is not there at all.
const TRANSLATED_ASKED: &[&str] = &["VICTORY_NODE_B128", "VICTORY_FLAT_COPY"];

/// Whether the code `switch` turns on or off is left out of the
/// translations by its variable's value `value`.
fn left_out(switch: &str, value: Option<&str>) -> bool {
    (TRANSLATED.contains(&switch) && value == Some("0")) || (TRANSLATED_ASKED.contains(&switch) && value.is_none_or(|v| v == "0"))
}

/// `text` read, but for the switches whose two sides would be the same
/// (`var`: a variable's value), which are given back too.
fn parse_with(text: &str, var: impl Fn(&str) -> Option<String>) -> (Option<Asked>, Vec<String>) {
    let mut parts = text.split(',').map(str::trim);
    let Some(seconds) = parts.next().and_then(|s| s.parse::<f64>().ok()).filter(|s| *s > 1.0) else {
        return (None, Vec::new());
    };
    let (switches, same): (Vec<String>, Vec<String>) = parts
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .partition(|s| !left_out(s, var(s).as_deref()));
    let asked = (!switches.is_empty() && switches.len() <= 8).then_some(Asked { seconds, switches });
    (asked, same)
}

#[cfg(test)]
fn parse(text: &str) -> Option<Asked> {
    parse_with(text, |_| None).0
}

fn asked() -> Option<&'static Asked> {
    static ASKED: OnceLock<Option<Asked>> = OnceLock::new();
    ASKED
        .get_or_init(|| {
            let (asked, same) = parse_with(&std::env::var("VICTORY_AB").ok()?, |name| std::env::var(name).ok());
            for name in same {
                if TRANSLATED_ASKED.contains(&name.as_str()) {
                    tracing::warn!("VICTORY_AB: without {name}=1 its code is not in the translations, so both of its sides would be the same: left out of the A/B (set {name}=1 to compare)");
                } else {
                    tracing::warn!("VICTORY_AB: {name}=0 leaves its code out of the translations, so both of its sides would be the same: left out of the A/B (unset {name} to compare)");
                }
            }
            asked
        })
        .as_ref()
}

/// The switches that are on now, a bit each.
static BITS: AtomicU32 = AtomicU32::new(0);

/// Whether `switch` is on now, if it is one of those that change.
pub(crate) fn pick(switch: &str) -> Option<bool> {
    bit(switch).map(on)
}

/// The number of `switch` among those that change.
pub(crate) fn bit(switch: &str) -> Option<u32> {
    Some(asked()?.switches.iter().position(|s| s == switch)? as u32)
}

/// Whether the switch of that number is on now.
pub(crate) fn on(bit: u32) -> bool {
    BITS.load(Relaxed) >> bit & 1 != 0
}

/// What the run has seen of the phase under way.
struct Phase {
    started: std::time::Instant,
    number: u64,
    began: std::time::Instant,
    last: std::time::Instant,
    drawn: u64,
    frames: Vec<f32>,
    draws: u64,
}

/// The frames' mean, median and nine tenths.
fn summary(frames: &mut [f32]) -> (f32, f32, f32) {
    if frames.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mean = frames.iter().sum::<f32>() / frames.len() as f32;
    frames.sort_by(f32::total_cmp);
    (mean, frames[frames.len() / 2], frames[frames.len() * 9 / 10])
}

/// For the panel: each switch that changes and whether it is on now, short
/// ("A/B: CARD STEPS GATE ON"): the person watching sees which phase this is.
pub(crate) fn shown() -> Option<String> {
    Some(shown_of(asked()?, BITS.load(Relaxed)))
}

fn shown_of(asked: &Asked, bits: u32) -> String {
    let parts: Vec<String> = asked
        .switches
        .iter()
        .enumerate()
        .map(|(n, s)| {
            let name = s.strip_prefix("VICTORY_").unwrap_or(s).replace('_', " ");
            format!("{name} {}", if bits >> n & 1 != 0 { "ON" } else { "OFF" })
        })
        .collect();
    format!("A/B: {}", parts.join(", "))
}

/// The title's present ends on this thread. `change`: called when another
/// phase begins, before any switch changes, with what `switch` is and what it
/// will be.
pub(crate) fn presented(change: impl Fn(&str, bool, bool)) {
    let Some(asked) = asked() else {
        return;
    };
    static PHASE: Mutex<Option<Phase>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let drawn = crate::draw::drawn();
    let mut phase = PHASE.lock().unwrap_or_else(|e| e.into_inner());
    let p = phase.get_or_insert_with(|| Phase {
        started: now,
        number: 0,
        began: now,
        last: now,
        drawn,
        frames: Vec::new(),
        draws: 0,
    });
    if (now - p.began).as_secs_f64() > 1.0 {
        p.frames.push((now - p.last).as_secs_f32() * 1000.0);
        p.draws += drawn.saturating_sub(p.drawn);
    }
    (p.last, p.drawn) = (now, drawn);
    let number = ((now - p.started).as_secs_f64() / asked.seconds) as u64;
    if number == p.number {
        return;
    }
    let bits = |number: u64| (number % (1 << asked.switches.len())) as u32;
    let (was, will) = (bits(p.number), bits(number));
    let (mean, median, most) = summary(&mut p.frames);
    let on: Vec<&str> = asked.switches.iter().enumerate().filter(|(n, _)| was >> n & 1 != 0).map(|(_, s)| s.as_str()).collect();
    tracing::info!(
        "A/B phase {} bits {was} on [{}]: {} frames, mean {mean:.1} ms, median {median:.1}, p90 {most:.1}, {:.0} draws a frame",
        p.number,
        on.join(" "),
        p.frames.len(),
        p.draws as f64 / p.frames.len().max(1) as f64
    );
    for (n, switch) in asked.switches.iter().enumerate() {
        change(switch, was >> n & 1 != 0, will >> n & 1 != 0);
    }
    BITS.store(will, Relaxed);
    (p.number, p.began, p.draws) = (number, now, 0);
    p.frames.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_and_seconds_are_read_and_frames_summed_up() {
        let a = parse("10, VICTORY_A,VICTORY_B").unwrap();
        assert_eq!((a.seconds, a.switches), (10.0, vec!["VICTORY_A".to_string(), "VICTORY_B".to_string()]));
        assert!(parse("10").is_none());
        assert!(parse("x,VICTORY_A").is_none());
        assert!(parse("0,VICTORY_A").is_none());
        assert_eq!(summary(&mut [30.0, 10.0, 20.0]), (20.0, 20.0, 30.0));
        assert_eq!(summary(&mut []), (0.0, 0.0, 0.0));
        assert_eq!(pick("VICTORY_NONE_SUCH"), None);
    }

    /// A switch whose variable leaves its code out of the translations is
    /// left out of the A/B when that variable is 0, and only then.
    #[test]
    fn a_switch_left_out_of_the_translations_is_left_out_of_the_a_b() {
        let zero = |name: &str| (name == "VICTORY_WALK_CYCLES" || name == "VICTORY_NODE_HALVES").then(|| "0".to_string());
        let (a, same) = parse_with("20,VICTORY_WALK_CYCLES,VICTORY_NODE_HALVES", zero);
        assert_eq!(a.unwrap().switches, ["VICTORY_NODE_HALVES"]);
        assert_eq!(same, ["VICTORY_WALK_CYCLES"]);
        let (a, same) = parse_with("20,VICTORY_WALK_CYCLES", zero);
        assert!(a.is_none());
        assert_eq!(same, ["VICTORY_WALK_CYCLES"]);
        let (a, same) = parse_with("20,VICTORY_WALK_CYCLES", |_| None);
        assert_eq!(a.unwrap().switches, ["VICTORY_WALK_CYCLES"]);
        assert!(same.is_empty());
        let (a, same) = parse_with("20,VICTORY_WALK_CYCLES", |_| Some("1".to_string()));
        assert_eq!(a.unwrap().switches, ["VICTORY_WALK_CYCLES"]);
        assert!(same.is_empty());
    }

    /// A switch whose code is in the translations only when its variable is
    /// set is left out of the A/B unless it is set, and not 0.
    #[test]
    fn a_switch_only_asked_into_the_translations_is_left_out_of_the_a_b_unless_asked() {
        let (a, same) = parse_with("20,VICTORY_FLAT_COPY,VICTORY_NODE_HALVES", |_| None);
        assert_eq!(a.unwrap().switches, ["VICTORY_NODE_HALVES"]);
        assert_eq!(same, ["VICTORY_FLAT_COPY"]);
        let (a, same) = parse_with("20,VICTORY_NODE_B128", |_| Some("0".to_string()));
        assert!(a.is_none());
        assert_eq!(same, ["VICTORY_NODE_B128"]);
        for name in ["VICTORY_NODE_B128", "VICTORY_FLAT_COPY"] {
            let (a, same) = parse_with(&format!("20,{name}"), |_| Some("1".to_string()));
            assert_eq!(a.unwrap().switches, [name]);
            assert!(same.is_empty());
        }
    }

    #[test]
    fn the_panel_names_each_switch_and_whether_it_is_on() {
        let a = parse("30,VICTORY_CARD_STEPS_GATE,VICTORY_NODE_HALVES").unwrap();
        assert_eq!(shown_of(&a, 0), "A/B: CARD STEPS GATE OFF, NODE HALVES OFF");
        assert_eq!(shown_of(&a, 1), "A/B: CARD STEPS GATE ON, NODE HALVES OFF");
        assert_eq!(shown_of(&a, 2), "A/B: CARD STEPS GATE OFF, NODE HALVES ON");
    }
}
