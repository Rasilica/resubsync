// One reader of the video, or the one that compares.
import { start } from "./engine.js";

/** Bytes to fetch at once, as each request to the browser takes a while. */
const CHUNK = 1 << 20;

const files = new FileReaderSync();
let engine;
let video;
let chunk = new Uint8Array();
let chunkAt = 0;

function read(offset, to) {
  if (offset < chunkAt || offset >= chunkAt + chunk.length) {
    chunk = new Uint8Array(files.readAsArrayBuffer(video.slice(offset, offset + CHUNK)));
    chunkAt = offset;
  }
  const part = chunk.subarray(offset - chunkAt, offset - chunkAt + to.length);
  to.set(part);
  return part.length;
}

const own = {
  async start(module, file) {
    video = file;
    engine = await start(module, read);
  },
  open: () => engine.open(video.size, video.name.split(".").pop()),
};

onmessage = async ({ data: { id, name, args } }) => {
  try {
    postMessage({ id, result: await (own[name] ?? engine[name])(...args) });
  } catch (error) {
    postMessage({ id, error: error.message });
  }
};
