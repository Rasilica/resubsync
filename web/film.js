// Listens to a video on several cores and matches subtitles to it.

/** Seconds per score and per window. The same as in src/align.rs and src/speech.rs. */
export const STEP = 256 / 16000;
const WINDOW = 20;
const MOST_READERS = 8;

let compiled;
const load = async () => {
  const response = await fetch(new URL("resubsync.wasm", import.meta.url));
  if (!response.ok) throw new Error(`resubsync.wasm: ${response.status}`);
  return WebAssembly.compile(await response.arrayBuffer());
};

/** The engine, compiled once. */
export async function engine() {
  compiled ??= load();
  try {
    return await compiled;
  } catch (error) {
    compiled = undefined;
    throw error;
  }
}

/** Calls into a worker. */
class Remote {
  #worker = new Worker(new URL("worker.js", import.meta.url), { type: "module" });
  #waiting = new Map();
  #last = 0;

  constructor() {
    this.#worker.onmessage = ({ data }) => {
      const { resolve, reject } = this.#waiting.get(data.id);
      this.#waiting.delete(data.id);
      if (data.error === undefined) resolve(data.result);
      else reject(new Error(data.error));
    };
    this.#worker.onerror = (event) => {
      for (const { reject } of this.#waiting.values()) reject(new Error(event.message));
    };
  }

  call(name, ...args) {
    const id = ++this.#last;
    this.#worker.postMessage({ id, name, args });
    return new Promise((resolve, reject) => this.#waiting.set(id, { resolve, reject }));
  }

  stop() {
    this.#worker.terminate();
  }
}

export class Film {
  /** Speech from 0 to 1 per STEP, or NaN where nobody has listened yet. */
  scores = new Float32Array();
  seconds = 0;
  /** Called whenever `scores` has changed. */
  onheard = () => {};
  #judge = new Remote();
  #readers;
  #turn = Promise.resolve();

  constructor(file) {
    this.file = file;
    const count = Math.min(navigator.hardwareConcurrency || 4, MOST_READERS);
    this.#readers = Array.from({ length: count }, () => new Remote());
  }

  async open() {
    const module = await engine();
    await Promise.all([this.#judge, ...this.#readers].map((r) => r.call("start", module, this.file)));
    const opened = await this.#readers[0].call("open");
    this.seconds = opened.seconds;
    await this.#judge.call("begin", opened);
    this.scores = new Float32Array(Math.floor(this.seconds / STEP) + 1).fill(NaN);
  }

  /**
   * The file with the times that fit the speech, and what had to be done.
   * @param onread receives the start and end of each cue as soon as they are known
   */
  async match(bytes, onread) {
    const before = await this.#judge.call("subtitle", bytes);
    onread(before);
    let fit;
    while (!(fit = await this.#judge.call("decide"))) {
      await this.#judge.call("learn", await this.#hear(await this.#judge.call("nextPass")));
    }
    const output = await this.#judge.call("rewrite");
    const after = await this.#judge.call("subtitle", output);
    return { fit, before, after, output };
  }

  /** Listens to what is still missing between two times. */
  async fill(from, to) {
    const last = Math.min(Math.ceil(to / WINDOW), Math.ceil(this.seconds / WINDOW));
    const missing = [];
    for (let window = Math.max(0, Math.floor(from / WINDOW)); window < last; window++) {
      const middle = Math.floor(((window + 0.5) * WINDOW) / STEP);
      if (Number.isNaN(this.scores[middle])) missing.push(window);
    }
    if (missing.length) await this.#hear(missing);
  }

  /** Readers can only go forward, so each round opens the video again and waits for the last. */
  #hear(windows) {
    const round = async () => {
      const queue = [...windows];
      const heard = [];
      await Promise.all(
        this.#readers.slice(0, queue.length).map(async (reader) => {
          await reader.call("open");
          while (queue.length) {
            const runs = await reader.call("listen", queue.shift());
            this.#keep(runs);
            heard.push(runs);
          }
        }),
      );
      const all = new Float32Array(heard.reduce((sum, runs) => sum + runs.length, 0));
      heard.reduce((at, runs) => (all.set(runs, at), at + runs.length), 0);
      return all;
    };
    const result = this.#turn.then(round);
    this.#turn = result.catch(() => {});
    return result;
  }

  #keep(runs) {
    for (let at = 0; at < runs.length; at += 2 + runs[at + 1]) {
      const first = runs[at];
      const scores = runs.subarray(at + 2, at + 2 + runs[at + 1]);
      this.scores.set(scores.subarray(0, Math.max(0, this.scores.length - first)), first);
    }
    this.onheard();
  }

  close() {
    for (const remote of [this.#judge, ...this.#readers]) remote.stop();
  }
}
