#!/usr/bin/env python3
"""Composes the launcher's built-in music, "Valhalla nights": an original, upbeat loop in the manner
of early 1990s West Coast funk-rap instrumentals, made here from sine and noise alone (no samples, no
one else's melody or recording), so it can ship with SlaktarnVI.

    python3 compose.py [out.ogg]      (needs numpy and ffmpeg with libopus)

32 bars at 98 beats a minute in G minor (Gm9, Cm9, Ebmaj7, D7), four sections of eight bars, at
full drive from the first bar: a heavy kick with a sub under it, snare and clap on two and four,
swung sixteenth hats and a shaker, a crash at each section; a busy, gliding bass; electric piano
stabs on the off beats; synth-brass stabs answering a high, gliding lead hook; a soft string pad
under it all. The reverb's tail is folded onto the start, so the end flows into the beginning when
it loops."""
import subprocess
import sys
import tempfile
import wave
from pathlib import Path

import numpy as np

RATE = 48_000
BPM = 98
BEAT = 60 / BPM
STEP = BEAT / 4  # a sixteenth
SWING = 0.16 * STEP  # late off-sixteenths
BAR = 4 * BEAT
BARS = 32
LENGTH = BARS * BAR
TAIL = 4.0
rng = np.random.default_rng(1992_08)  # the same track every time

N = int((LENGTH + TAIL) * RATE)
left = np.zeros(N)
right = np.zeros(N)


def midi(n: float) -> float:
    return 440.0 * 2 ** ((n - 69) / 12)


def add(start: float, sig_l: np.ndarray, sig_r: np.ndarray | None = None) -> None:
    i = int(start * RATE)
    sig_r = sig_l if sig_r is None else sig_r
    n = min(len(sig_l), N - i)
    if n > 0:
        left[i:i + n] += sig_l[:n]
        right[i:i + n] += sig_r[:n]


def times(dur: float) -> np.ndarray:
    return np.arange(int(dur * RATE)) / RATE


def env(t: np.ndarray, attack: float, release: float, dur: float) -> np.ndarray:
    return np.minimum(1.0, t / max(attack, 1e-4)) * np.clip((dur - t) / max(release, 1e-4), 0.0, 1.0)


def swung(step: int) -> float:
    return step * STEP + (SWING if step % 2 else 0.0)


# G minor, two bars a chord: (bass root, chord tones for the keys, the stabs and the pad).
CHORDS = [
    (43, [58, 62, 65, 69]),  # Gm9: Bb D F A over G
    (36, [58, 63, 67, 70]),  # Cm9: Bb Eb G Bb over C
    (39, [58, 62, 65, 67]),  # Ebmaj7: Bb D F G over Eb
    (38, [57, 60, 63, 66]),  # D7(b9): A C Eb F# over D
]


def chord_at(bar: int) -> tuple[int, list[int]]:
    return CHORDS[(bar // 2) % len(CHORDS)]


# ---- Drums.
def kick(at: float, level: float) -> None:
    t = times(0.6)
    f = 46 + 110 * np.exp(-t * 32)
    body = np.sin(2 * np.pi * np.cumsum(f) / RATE) * np.exp(-t * 5.5)
    sub = np.sin(2 * np.pi * 44 * t) * np.exp(-t * 4.0) * 0.5
    click = rng.standard_normal(len(t)) * np.exp(-t * 500) * 0.35
    add(at, level * np.tanh(1.2 * (body + sub + 0.5 * click)) / 1.2 * 1.6)


def snare(at: float, level: float) -> None:
    t = times(0.4)
    tone = np.sin(2 * np.pi * 190 * t) * np.exp(-t * 20) + 0.5 * np.sin(2 * np.pi * 330 * t) * np.exp(-t * 30)
    noise = rng.standard_normal(len(t))
    noise = noise - np.convolve(noise, np.ones(5) / 5, mode="same")
    s = 0.6 * tone + 0.6 * np.convolve(noise, np.ones(3) / 3, mode="same") * np.exp(-t * 12)
    add(at, level * s * 0.95, level * s * 1.05)


def clap(at: float, level: float) -> None:
    t = times(0.3)
    noise = rng.standard_normal(len(t))
    noise = noise - np.convolve(noise, np.ones(4) / 4, mode="same")
    bursts = sum(np.exp(-np.maximum(t - d, 0) * 60) * (t >= d) for d in (0.0, 0.010, 0.021))
    s = noise * bursts * np.exp(-t * 8) * 0.55
    add(at, level * s * 1.1, level * s * 0.9)


def hat(at: float, level: float, open_: bool = False) -> None:
    t = times(0.32 if open_ else 0.05)
    noise = rng.standard_normal(len(t))
    noise = np.convolve(np.diff(noise, prepend=0), np.ones(3) / 3, mode="same")  # bright, not harsh
    s = noise * np.exp(-t * (10 if open_ else 90))
    add(at, level * s * 0.8, level * s * 1.2)


def shaker(at: float, level: float) -> None:
    t = times(0.07)
    noise = rng.standard_normal(len(t))
    s = np.convolve(np.diff(noise, prepend=0), np.ones(4) / 4, mode="same") * env(t, 0.012, 0.05, 0.07)
    add(at, level * s * 1.2, level * s * 0.8)


def crash(at: float, level: float) -> None:
    t = times(2.2)
    noise = rng.standard_normal(len(t))
    s = np.convolve(np.diff(noise, prepend=0), np.ones(3) / 3, mode="same") * np.exp(-t * 2.2) * 0.8
    add(at, level * s, level * np.roll(s, 37))


# ---- A gliding voice: one oscillator over the whole track, its pitch sliding from note to note.
def glide_voice(notes: list[tuple[float, float, int]], glide: float, vibrato: float) -> tuple[np.ndarray, np.ndarray]:
    """(start, length, note) in order: the pitch (Hz, per sample) and the loudness (0 to 1)."""
    pitch = np.full(N, midi(notes[0][2]))
    loud = np.zeros(N)
    for k, (start, dur, note) in enumerate(notes):
        i0, i1 = int(start * RATE), min(N, int((start + dur) * RATE))
        f = midi(note)
        prev = midi(notes[k - 1][2]) if k else f
        g = min(int(glide * RATE), i1 - i0)
        pitch[i0:i1] = f
        if g > 0 and prev != f:
            pitch[i0:i0 + g] = prev * (f / prev) ** (np.arange(g) / g)
        if k + 1 < len(notes):
            pitch[i1:int(notes[k + 1][0] * RATE)] = f
        t = np.arange(i1 - i0) / RATE
        loud[i0:i1] = np.maximum(loud[i0:i1], env(t, 0.008, 0.04, dur))
    if vibrato:
        t = np.arange(N) / RATE
        pitch *= 1 + vibrato * np.sin(2 * np.pi * 5.6 * t)
    return pitch, loud


# ---- The bass: busy sixteenths, a band-limited saw whose brightness falls after each note's start
# (a filter's sweep, by harmonics), a sine an octave down, sliding between notes.
riff = [(0, 2, 0), (2, 1, 0), (3, 1, 12), (5, 1, 0), (6, 2, 10), (8, 2, 0), (10, 1, 7),
        (11, 1, 10), (12, 2, 12), (14, 1, 10), (15, 1, 7)]  # (sixteenth, sixteenths, interval)
bass_line = []
for bar in range(BARS):
    root, _ = chord_at(bar)
    for step, length, interval in riff:
        if bar % 2 == 1 and step >= 12:
            interval = {12: 3, 14: 5, 15: 6}[step]  # a run back up to the next chord
        bass_line.append((bar * BAR + swung(step), length * STEP * 0.92, root + interval))
pitch, loud = glide_voice(bass_line, 0.035, 0.0)
phase = 2 * np.pi * np.cumsum(pitch) / RATE
starts = np.zeros(N, bool)
for at, _, _ in bass_line:
    starts[int(at * RATE)] = True
idx = np.where(starts, np.arange(N), 0)
np.maximum.accumulate(idx, out=idx)
since = (np.arange(N) - idx) / RATE
bright = 3.0 + 12 * np.exp(-since * 9)
bass = 1.0 * np.sin(phase / 2)
for k in range(1, 18):
    bass += np.sin(k * phase) / k * 0.6 / (1 + (k / bright) ** 4)
bass = np.tanh(1.05 * bass * loud) * 0.42
left += bass
right += bass


# ---- Electric piano stabs on the off beats.
def epiano(note: int, level: float, dur: float) -> np.ndarray:
    t = times(dur + 0.3)
    f = midi(note)
    index = 1.2 * np.exp(-t * 7) + 0.1
    s = np.sin(2 * np.pi * f * t + index * np.sin(2 * np.pi * f * t))
    return level * s * np.exp(-t * 3.0) * env(t, 0.003, 0.12, dur + 0.3)


for bar in range(BARS):
    _, tones = chord_at(bar)
    for step, length in ((2, 2), (7, 1), (10, 2), (14, 2)):
        sig = sum(epiano(n, 0.030, length * STEP) for n in tones)
        add(bar * BAR + swung(step), sig * 0.9, sig * 1.1)


# ---- Synth-brass stabs: detuned band-limited saws, short and bright, answering the hook.
def brass(notes: list[int], at: float, dur: float, level: float) -> None:
    t = times(dur + 0.15)
    e = env(t, 0.012, 0.12, dur + 0.15) * (0.75 + 0.25 * np.exp(-t * 8))
    for n in notes:
        for cents, pan in ((-9, 0.7), (9, 1.3)):
            f = midi(n) * 2 ** (cents / 1200)
            s = sum(np.sin(2 * np.pi * f * k * t + k) / k for k in range(1, 12)) * e * level
            add(at, s * (2 - pan), s * pan)


for bar in range(BARS):
    _, tones = chord_at(bar)
    section = bar // 8
    b0 = bar * BAR
    if bar % 2 == 1:  # the answer: two stabs at the end of every second bar
        brass(tones[1:], b0 + swung(10), 1.5 * STEP, 0.010)
        brass(tones[1:], b0 + swung(14), 2.5 * STEP, 0.012)
    if section in (1, 3) and bar % 2 == 0:  # more of them in the second and the last sections
        brass(tones[1:], b0 + swung(6), 1.5 * STEP, 0.009)

# ---- A soft string pad.
for bar in range(0, BARS, 2):
    _, tones = chord_at(bar)
    t = times(2 * BAR + 0.8)
    e = env(t, 0.7, 0.8, 2 * BAR + 0.8)
    for n in tones:
        for cents, side in ((-7, 0), (7, 1)):
            f = midi(n - 12) * 2 ** (cents / 1200)
            s = sum(np.sin(2 * np.pi * f * k * t + k) / k ** 1.7 for k in range(1, 7)) * e * 0.006
            add(bar * BAR, s if side == 0 else s * 0.3, s * 0.3 if side == 0 else s)

# ---- The lead hook: a high sine with its octave, gliding, with vibrato; in every section, an
# octave higher in the last one.
hook = [  # (beat in the four-bar hook, beats, note)
    (0, 0.75, 79), (0.75, 0.75, 82), (1.5, 2.5, 86), (4.5, 0.5, 84), (5, 1, 82), (6, 2, 79),
    (8, 0.75, 77), (8.75, 0.75, 79), (9.5, 1.5, 82), (11, 1, 81), (12, 1, 79), (13, 3, 78),
]
lead_notes = []
for section in range(4):
    up = 12 if section == 3 else 0
    for half in (0, 1):
        start = (section * 8 + half * 4) * BAR
        for beat, beats, note in hook:
            # The second half ends on the tonic instead: a question, then an answer.
            n = 74 if half == 1 and beat == 13 else note
            lead_notes.append((start + beat * BEAT, beats * BEAT * 0.95, n + up - (12 if section == 3 and n > 84 else 0)))
pitch, loud = glide_voice(lead_notes, 0.09, 0.007)
phase = 2 * np.pi * np.cumsum(pitch) / RATE
smooth = np.convolve(loud, np.ones(600) / 600, mode="same")
lead = (np.sin(phase) + 0.25 * np.sin(2 * phase) + 0.08 * np.sin(3 * phase)) * smooth * 0.095
left += lead * 0.85
right += lead * 1.15

# ---- The drums: full from the first bar, a fill every fourth bar, a crash at each section.
for bar in range(BARS):
    b0 = bar * BAR
    fill = bar % 4 == 3
    if bar % 8 == 0:
        crash(b0, 0.10)
    for step in range(16):
        at = b0 + swung(step)
        if step in (0, 3, 8, 10) or (fill and step in (13, 14)):
            kick(at, 0.70 if step in (0, 8) else 0.55)
        if step in (4, 12):
            snare(at, 0.38)
            clap(at, 0.26)
        if fill and step in (11, 15):
            snare(at, 0.18)
        hat(at, (0.08 if step % 4 == 2 else 0.05) * (0.8 + 0.4 * rng.random()), step == 14 and not fill)
        shaker(at, 0.035 if step % 2 else 0.02)


# ---- A short room.
def reverb(x: np.ndarray, seed: int, length: float, decay: float) -> np.ndarray:
    r = np.random.default_rng(seed)
    n = int(length * RATE)
    t = np.arange(n) / RATE
    ir = r.standard_normal(n) * np.exp(-t * decay)
    ir = np.convolve(ir, np.ones(8) / 8, mode="same")
    ir /= np.sqrt(np.sum(ir ** 2))
    size = 1 << int(np.ceil(np.log2(len(x) + n)))
    return np.fft.irfft(np.fft.rfft(x, size) * np.fft.rfft(ir, size), size)[:len(x)]


left, right = left + 0.18 * reverb(left, 1, 1.4, 4.0), right + 0.18 * reverb(right, 2, 1.4, 4.0)

# Fold the tail onto the start, keep one loop, 10 ms fades at both ends.
L = int(LENGTH * RATE)
for ch in (left, right):
    ch[:N - L] += ch[L:]
left, right = left[:L], right[:L]
fade = np.linspace(0.0, 1.0, int(0.010 * RATE))
for ch in (left, right):
    ch[:len(fade)] *= fade
    ch[-len(fade):] *= fade[::-1]

# Level: only a soft limit on the loudest peaks (no grit), then the peak at -2.5 dB.
mix = np.stack([left, right], axis=1)
peak = np.max(np.abs(mix))
mix = np.tanh(mix / peak * 1.1) / np.tanh(1.1) * peak
mix *= 10 ** (-2.5 / 20) / np.max(np.abs(mix))

out = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).with_name("valhalla-nights.ogg"))
with tempfile.TemporaryDirectory() as d:
    wav = Path(d) / "track.wav"
    with wave.open(str(wav), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes((mix * 32767).astype("<i2").tobytes())
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", str(wav), "-c:a", "libopus",
                    "-b:a", "160k", "-metadata", "title=Valhalla nights", "-metadata", "artist=SlaktarnVI",
                    "-metadata", "comment=Original, composed by compose.py from sine and noise", str(out)],
                   check=True)
print(f"{out}: {LENGTH:.1f} s")
