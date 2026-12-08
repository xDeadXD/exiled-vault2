/**
 * Subtle warm dark-RPG two-tone antique chime synthesized via pure Web Audio API
 * (zero external audio files, zero network requests, safely ignores autoplay blocks).
 */
let sharedAudioCtx: AudioContext | null = null;

function getAudioContext(): AudioContext | null {
  if (typeof window === "undefined") return null;
  const Ctx =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctx) return null;
  if (!sharedAudioCtx) {
    sharedAudioCtx = new Ctx();
  }
  return sharedAudioCtx;
}

export function playLiveAlertChime(volume = 0.14): void {
  try {
    const ctx = getAudioContext();
    if (!ctx) return;
    if (ctx.state === "suspended") {
      void ctx.resume().catch(() => {});
    }

    const now = ctx.currentTime;
    const clampedVol = Math.max(0.02, Math.min(0.35, volume));

    // Gentle D5 (587.33 Hz) -> A5 (880 Hz) antique chime
    const notes: [number, number, number][] = [
      [587.33, 0.0, 0.28],
      [880.0, 0.11, 0.42],
    ];

    for (const [freq, offset, dur] of notes) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "triangle";
      osc.frequency.setValueAtTime(freq, now + offset);

      gain.gain.setValueAtTime(0.0001, now + offset);
      gain.gain.exponentialRampToValueAtTime(clampedVol, now + offset + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + offset + dur);

      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + offset);
      osc.stop(now + offset + dur + 0.02);
    }
  } catch {
    // Gracefully skip audio when headless browser or OS blocks playback
  }
}
