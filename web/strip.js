// Draws voices above the subtitles that should go with them.
import { STEP } from "./film.js";

const SLIDE = 1100;
/** Longest part, in seconds, in which single subtitles can be told apart. */
const CLOSE = 120;
const still = matchMedia("(prefers-reduced-motion: reduce)");

export class Strip {
  /** Speech from 0 to 1 per `step` seconds, or NaN where it is unknown. */
  scores = new Float32Array();
  step = STEP;
  /** Start and end of each cue, one after the other, before and after the correction. */
  before = [];
  after = [];
  /** The part of the video to show, in seconds. */
  from = 0;
  span = 1;
  hasClock = false;
  #canvas;
  #colors;
  /** 0 shows `before` and 1 shows `after`. */
  #mix = 0;
  #slide = 0;
  #frame = 0;

  constructor(canvas) {
    this.#canvas = canvas;
    const style = getComputedStyle(canvas);
    const color = (name) => style.getPropertyValue(name).trim();
    this.#colors = {
      voice: color("--voice"),
      light: color("--on-film"),
      subtitle: color("--subtitle"),
    };
    new ResizeObserver(() => this.draw()).observe(canvas);
  }

  /** Moves the subtitles to where they are after the correction, or back. */
  slide(isAfter) {
    cancelAnimationFrame(this.#slide);
    const [start, goal] = [this.#mix, Number(isAfter)];
    if (still.matches) {
      this.#mix = goal;
      this.draw();
      return;
    }
    const began = performance.now();
    const move = (now) => {
      const part = Math.min(1, Math.max(0, now - began) / SLIDE);
      this.#mix = start + (goal - start) * (1 - (1 - part) ** 4);
      this.draw();
      if (part < 1) this.#slide = requestAnimationFrame(move);
    };
    this.#slide = requestAnimationFrame(move);
  }

  /** Shows one state at once. */
  set(isAfter) {
    cancelAnimationFrame(this.#slide);
    this.#mix = Number(isAfter);
    this.draw();
  }

  draw() {
    this.#frame ||= requestAnimationFrame(() => {
      this.#frame = 0;
      this.#paint();
    });
  }

  #paint() {
    const { clientWidth: width, clientHeight: height } = this.#canvas;
    const scale = devicePixelRatio || 1;
    this.#canvas.width = Math.round(width * scale);
    this.#canvas.height = Math.round(height * scale);
    const ink = this.#canvas.getContext("2d");
    ink.scale(scale, scale);
    const x = (time) => ((time - this.from) / this.span) * width;
    const [middle, reach, top, thick] = [height * 0.42, height * 0.27, height * 0.74, height * 0.11];

    // Each subtitle throws light on what is said while it shows.
    const blocks = this.#cues(x, width);
    ink.fillStyle = this.#colors.light;
    ink.globalAlpha = 0.13;
    if (this.span <= CLOSE) for (const [left, wide] of blocks) ink.fillRect(left, 0, wide, top);
    ink.globalAlpha = 1;
    ink.fillStyle = this.#colors.subtitle;
    ink.beginPath();
    for (const [left, wide] of blocks) ink.roundRect(left, top, wide, thick, Math.min(3, wide / 2));
    ink.fill();

    this.#voices(ink, width, middle, reach);
    if (this.hasClock) this.#clock(ink, x, width, height);
  }

  /** Left edge and width of every visible cue. */
  #cues(x, width) {
    const blocks = [];
    // Far moves would only be a blur, so cues come from just outside the picture.
    const near = (by) => Math.max(-width, Math.min(width, by));
    for (let i = 0; i < this.before.length; i += 2) {
      const own = this.#mix < 0.5 ? this.before : this.after;
      const [old, now] = [x(this.before[i]), x((this.after.length ? this.after : this.before)[i])];
      const left = this.#mix < 1 ? now + near(old - now) * (1 - this.#mix) : now;
      const wide = ((own[i + 1] - own[i]) / this.span) * width;
      // Lines of a missing scene last a millisecond.
      if (left + wide < 0 || left > width || own[i + 1] - own[i] < 0.01) continue;
      blocks.push([left, Math.max(1, wide - 1)]);
    }
    return blocks;
  }

  #voices(ink, width, middle, reach) {
    const each = 2;
    const heights = [];
    for (let left = 0; left < width; left += each) {
      const at = (px) => Math.floor((this.from + (px / width) * this.span) / this.step);
      const [first, last] = [at(left), Math.max(at(left) + 1, at(left + each))];
      let loudest = NaN;
      for (let i = Math.max(0, first); i < Math.min(last, this.scores.length); i++) {
        if (!(this.scores[i] <= loudest)) loudest = Number.isNaN(this.scores[i]) ? loudest : this.scores[i];
      }
      heights.push(loudest);
    }
    const half = heights.map((height, i) => {
      const around = heights.slice(Math.max(0, i - 2), i + 3).filter((h) => h >= 0);
      return Number.isNaN(height) ? 0 : 0.75 + (reach * around.reduce((sum, h) => sum + h, 0)) / around.length;
    });
    ink.fillStyle = this.#colors.voice;
    ink.beginPath();
    for (let i = 0; i < half.length; i++) {
      if (!half[i]) continue;
      const [left, next] = [i * each, half[i + 1] || half[i]];
      ink.moveTo(left, middle - half[i]);
      ink.lineTo(left + each, middle - next);
      ink.lineTo(left + each, middle + next);
      ink.lineTo(left, middle + half[i]);
    }
    ink.fill();
  }

  #clock(ink, x, width, height) {
    const every = [5, 10, 20, 30].find((s) => (s / this.span) * width > 90) ?? 60;
    ink.font = `12px ${getComputedStyle(this.#canvas).fontFamily}`;
    ink.textAlign = "center";
    ink.fillStyle = this.#colors.voice;
    for (let t = Math.ceil(this.from / every) * every; t < this.from + this.span; t += every) {
      if (x(t) > 90 && x(t) < width - 30) ink.fillText(clock(t), x(t), height - 9);
    }
  }
}

export function clock(seconds) {
  const s = Math.max(0, Math.floor(seconds));
  const two = (n) => String(n).padStart(2, "0");
  return `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}
