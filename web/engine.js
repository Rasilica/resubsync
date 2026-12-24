// Calls the functions of src/web.rs. The page runs it in workers, the tests in Node.

/** @param read copies up to `length` bytes of the video at `offset` into a Uint8Array */
export async function start(module, read) {
  const { exports } = await WebAssembly.instantiate(module, {
    page: {
      read: (offset, to, length) =>
        read(offset, new Uint8Array(exports.memory.buffer, to >>> 0, length >>> 0)),
    },
  });

  function call(name, input, ...numbers) {
    if (input) {
      const to = exports.room(input.byteLength) >>> 0;
      const bytes = new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
      new Uint8Array(exports.memory.buffer).set(bytes, to);
    }
    const isOk = exports[name](...numbers);
    const from = exports.output() >>> 0;
    const output = exports.memory.buffer.slice(from, from + (exports.output_length() >>> 0));
    if (!isOk) throw new Error(new TextDecoder().decode(output));
    return output;
  }

  return {
    /** The index of the video for each subtitle, or -1. */
    pair(videos, subtitles) {
      const paths = [...videos, "", ...subtitles].map((path) => `${path}\0`).join("");
      return [...new Int32Array(call("pair", new TextEncoder().encode(paths)))];
    },
    /** The length of the video and the cues of a subtitle inside it. */
    open(size, extension) {
      const [seconds, ...cues] = new Float64Array(
        call("open", new TextEncoder().encode(extension), size),
      );
      return { seconds, cues };
    },
    listen: (window) => new Float32Array(call("listen", null, window)),
    begin: ({ seconds, cues }) => void call("begin", new Float64Array(cues), seconds),
    nextPass: () => [...new Uint32Array(call("next_pass"))],
    learn: (runs) => void call("learn", runs),
    subtitle: (bytes) => new Float64Array(call("subtitle", bytes)),
    decide() {
      const json = new TextDecoder().decode(call("decide"));
      return json ? JSON.parse(json) : null;
    },
    rewrite: () => new Uint8Array(call("rewrite")),
  };
}
