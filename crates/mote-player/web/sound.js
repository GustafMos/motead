// Plays blocks of samples (left half, right half) and tells the page how many are left.
class MoteSound extends AudioWorkletProcessor {
  constructor() {
    super();
    this.blocks = [];
    this.at = 0;
    this.queued = 0;
    this.asked = false;
    this.port.onmessage = ({ data }) => {
      this.blocks.push(data);
      this.queued += data.length / 2;
      this.asked = false;
    };
  }
  process(_, [[left, right]]) {
    let i = 0;
    while (i < left.length && this.blocks.length) {
      const b = this.blocks[0], half = b.length / 2;
      const n = Math.min(left.length - i, half - this.at);
      left.set(b.subarray(this.at, this.at + n), i);
      right.set(b.subarray(half + this.at, half + this.at + n), i);
      i += n;
      this.at += n;
      this.queued -= n;
      if (this.at === half) {
        this.blocks.shift();
        this.at = 0;
      }
    }
    if (this.queued < 3072 && !this.asked) {
      this.asked = true;
      this.port.postMessage(this.queued);
    }
    return true;
  }
}
registerProcessor("mote-sound", MoteSound);
