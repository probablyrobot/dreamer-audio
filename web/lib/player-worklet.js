// Plays one or two sounds in time with each other, block by block, on
// the audio thread. Everything it needs to go on is kept between blocks:
// where it is, how much of each sound is let through, and what it was
// last told. So what gives it its samples could one day be something
// that makes them as it goes, and not only sound made beforehand.
//
// It is told, through its port:
//   { sounds: [Float32Array, ...] }   the samples, all at the context's rate
//   { playing, side, gains: [a, b], region: [from, to] | null, restart }
// and tells, ten times a second: { position } in seconds.
class Sounds extends AudioWorkletProcessor {
  constructor() {
    super();
    this.sounds = [];
    this.playing = false;
    this.side = 0;
    this.gains = [1, 1];
    // How much of each is let through right now: it moves to where it
    // should be over five milliseconds, so that a switch does not click.
    this.through = [0, 0];
    this.at = 0;
    this.from = 0;
    this.to = 0;
    this.told = 0;
    this.port.onmessage = (event) => this.set(event.data);
  }

  set(asked) {
    if (asked.sounds) {
      this.sounds = asked.sounds;
      this.at = 0;
      this.through = [0, 0];
    }
    if (asked.playing !== undefined) this.playing = asked.playing;
    if (asked.side !== undefined) this.side = asked.side;
    if (asked.gains) this.gains = asked.gains;
    if (asked.region !== undefined) {
      const length = Math.min(...this.sounds.map((sound) => sound.length));
      const [from, to] = asked.region ?? [0, length / sampleRate];
      this.from = Math.max(0, Math.min(length - 1, Math.round(from * sampleRate)));
      this.to = Math.max(this.from + 1, Math.min(length, Math.round(to * sampleRate)));
    }
    if (asked.restart) this.at = this.from;
  }

  process(inputs, outputs) {
    const out = outputs[0];
    const frames = out[0].length;
    const step = 1 / (0.005 * sampleRate);
    if (this.sounds.length > 0 && this.to > this.from) {
      for (let n = 0; n < frames; n += 1) {
        if (this.at < this.from || this.at >= this.to) this.at = this.from;
        let sample = 0;
        for (let s = 0; s < this.sounds.length; s += 1) {
          const wanted = this.playing && s === this.side ? this.gains[s] : 0;
          const now = this.through[s];
          this.through[s] = now + Math.max(-step, Math.min(step, wanted - now));
          sample += this.sounds[s][this.at] * this.through[s];
        }
        // A file may hold more than full scale; what is played does not.
        out[0][n] = Math.max(-1, Math.min(1, sample));
        // Where it is stays put while it is stopped and has died away.
        if (this.playing || this.through[0] > 0 || this.through[1] > 0) this.at += 1;
      }
      for (let channel = 1; channel < out.length; channel += 1) out[channel].set(out[0]);
    }
    this.told += frames;
    if (this.told >= sampleRate / 10) {
      this.told = 0;
      this.port.postMessage({ position: this.at / sampleRate });
    }
    return true;
  }
}

registerProcessor("daudio-sounds", Sounds);
