/**
 * Small sounds, made on the spot instead of played from files. Quiet, short,
 * and off with one click.
 */
const KEY = "arcforge.sound";

let context: AudioContext | null = null;

export function soundOn(): boolean {
  try {
    return localStorage.getItem(KEY) !== "off";
  } catch {
    return true;
  }
}

export function setSound(on: boolean): void {
  try {
    localStorage.setItem(KEY, on ? "on" : "off");
  } catch {
    // It still applies until the window closes.
  }
  muted = !on;
}

let muted = !soundOn();

/** [from Hz, to Hz, start s, length s, loudness] */
type Note = [number, number, number, number, number];

const SOUNDS = {
  tap: [[520, 660, 0, 0.05, 0.03]],
  open: [[330, 495, 0, 0.09, 0.03], [495, 742, 0.05, 0.12, 0.022]],
  play: [[110, 440, 0, 0.28, 0.05], [220, 880, 0.06, 0.3, 0.035], [660, 1320, 0.2, 0.22, 0.02]],
  done: [[587, 587, 0, 0.12, 0.035], [880, 880, 0.1, 0.22, 0.03]],
  hangup: [[440, 440, 0, 0.1, 0.035], [330, 330, 0.11, 0.18, 0.03]],
  problem: [[220, 160, 0, 0.18, 0.045]],
} satisfies Record<string, Note[]>;

/** Heard even with the interface muted: a call is not decoration. */
export function ringOnce(incoming: boolean): void {
  sing(
    incoming
      ? [[659, 659, 0, 0.16, 0.12], [831, 831, 0.18, 0.16, 0.12], [988, 988, 0.36, 0.3, 0.12], [831, 831, 0.72, 0.16, 0.1], [988, 988, 0.9, 0.34, 0.1]]
      : [[425, 425, 0, 0.9, 0.03]],
  );
}

export function play(sound: keyof typeof SOUNDS): void {
  if (!muted) sing(SOUNDS[sound]);
}

function sing(notes: Note[]): void {
  try {
    context ??= new AudioContext();
    if (context.state === "suspended") void context.resume();
    const start = context.currentTime;
    for (const [from, to, after, length, loudness] of notes) {
      const tone = context.createOscillator();
      const volume = context.createGain();
      tone.type = "triangle";
      tone.frequency.setValueAtTime(from, start + after);
      tone.frequency.exponentialRampToValueAtTime(to, start + after + length);
      volume.gain.setValueAtTime(0.0001, start + after);
      volume.gain.exponentialRampToValueAtTime(loudness, start + after + 0.012);
      volume.gain.exponentialRampToValueAtTime(0.0001, start + after + length);
      tone.connect(volume).connect(context.destination);
      tone.start(start + after);
      tone.stop(start + after + length + 0.02);
    }
  } catch {
    // No sound device. Nothing is lost.
  }
}
