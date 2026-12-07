//! The title's Bink movie playing now, told by `larp_hle::modules::bink` (on a native ultrawide
//! output only): its picture's size and when its last frame was asked for. The draw that shows
//! it is kept 16:9 with black at the sides (`crate::draw`), not stretched across the width.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Width | height << 32 of the movie last told (0: none yet).
static SIZE: AtomicU64 = AtomicU64::new(0);
/// Milliseconds since [`start`] when a frame of it was last asked for, plus one (0: never).
static AT: AtomicU64 = AtomicU64::new(0);

/// A frame with at most this many draws is a movie's (a few for its picture and the interface over
/// it); the game's world takes thousands (about 9,000 at 1440p, 2026-12-07). A movie that plays
/// inside the world (a screen in a room, 1920x1080) is never one shown over the whole output.
const QUIET_DRAWS: u64 = 300;

/// The frame last seen by [`note_draw`], the draws counted at its start, and the previous frame's
/// draws (`u64::MAX` before one is known).
static FRAME_SEEN: AtomicU64 = AtomicU64::new(u64::MAX);
static DRAWS_AT_START: AtomicU64 = AtomicU64::new(0);
static LAST_FRAME_DRAWS: AtomicU64 = AtomicU64::new(u64::MAX);

/// A draw of `frame`, with `drawn` draws made since the start: at a new frame, the previous one's
/// draws are kept.
pub(crate) fn note_draw(frame: u64, drawn: u64) {
    let seen = FRAME_SEEN.load(Ordering::Relaxed);
    if seen != frame && FRAME_SEEN.compare_exchange(seen, frame, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        let start = DRAWS_AT_START.swap(drawn, Ordering::Relaxed);
        if seen != u64::MAX {
            LAST_FRAME_DRAWS.store(drawn.saturating_sub(start), Ordering::Relaxed);
        }
    }
}

/// Whether the previous frame was a movie's alone (few draws), not the game's world.
pub(crate) fn quiet_frame() -> bool {
    LAST_FRAME_DRAWS.load(Ordering::Relaxed) <= QUIET_DRAWS
}

/// A movie counts as playing this long after its last frame was asked for.
const PLAYING_FOR: Duration = Duration::from_millis(250);

fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

fn millis_now() -> u64 {
    u64::try_from(start().elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// A frame of a `width` x `height` movie is being played.
pub fn playing(width: u32, height: u32) {
    if width == 0 || height == 0 {
        return;
    }
    SIZE.store(u64::from(width) | u64::from(height) << 32, Ordering::Relaxed);
    AT.store(millis_now() + 1, Ordering::Relaxed);
}

/// The size of the movie playing now, if one is.
pub(crate) fn now() -> Option<(u32, u32)> {
    let at = AT.load(Ordering::Relaxed);
    if at == 0 || millis_now().saturating_sub(at - 1) > PLAYING_FOR.as_millis() as u64 {
        return None;
    }
    let size = SIZE.load(Ordering::Relaxed);
    Some((size as u32, (size >> 32) as u32))
}

/// Whether a texture of `texture` size holds a picture of a `movie` size: the same, or padded up
/// to a little more (a decoder's planes are often a multiple of 16 or 32 pixels).
pub(crate) fn texture_is_movie(texture: (u32, u32), movie: (u32, u32)) -> bool {
    texture.0 >= movie.0 && texture.0 <= movie.0 + 64 && texture.1 >= movie.1 && texture.1 <= movie.1 + 64
}

/// The part of a `target` (width, height) a 16:9 picture takes, kept whole and centred: the
/// viewport's left edge and width (the height is the target's). `None` for a target not wider
/// than 16:9, where the picture fills it as before.
pub(crate) fn centred_16_9(target: (f32, f32)) -> Option<(f32, f32)> {
    let (w, h) = target;
    if h <= 0.0 || w / h <= 16.0 / 9.0 + 0.01 {
        return None;
    }
    let width = (h * 16.0 / 9.0).round();
    Some((((w - width) / 2.0).round(), width))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_movie_is_kept_16_9_in_the_middle_of_a_wide_target() {
        // 3440x1440: 2560 wide, 440 at each side; the virtual stage 5160x2160: 3840, 660 each side.
        assert_eq!(centred_16_9((3440.0, 1440.0)), Some((440.0, 2560.0)));
        assert_eq!(centred_16_9((5160.0, 2160.0)), Some((660.0, 3840.0)));
        assert_eq!(centred_16_9((5120.0, 1440.0)), Some((1280.0, 2560.0)));
        // A 16:9 target: as before.
        assert_eq!(centred_16_9((2560.0, 1440.0)), None);
        assert_eq!(centred_16_9((3840.0, 2160.0)), None);
    }

    #[test]
    fn the_movie_is_known_by_its_picture_s_size() {
        assert!(texture_is_movie((1920, 1080), (1920, 1080)));
        assert!(texture_is_movie((1920, 1088), (1920, 1080)), "padded to 16");
        assert!(!texture_is_movie((960, 540), (1920, 1080)), "a half-size chroma plane is not the picture");
        assert!(!texture_is_movie((3840, 2160), (1920, 1080)));
    }

    #[test]
    fn only_a_quiet_frame_is_a_movie_s() {
        assert!(!quiet_frame(), "nothing known yet: not quiet");
        note_draw(10, 1000);
        note_draw(11, 1012); // frame 10 had 12 draws
        assert!(quiet_frame());
        note_draw(12, 10_012); // frame 11 had 9,000 (the world)
        assert!(!quiet_frame());
        note_draw(12, 10_050); // the same frame: nothing changes
        assert!(!quiet_frame());
    }

    #[test]
    fn a_movie_plays_until_its_frames_stop() {
        assert_eq!(now(), None);
        playing(1920, 1080);
        assert_eq!(now(), Some((1920, 1080)));
        std::thread::sleep(PLAYING_FOR + Duration::from_millis(60));
        assert_eq!(now(), None);
    }
}
