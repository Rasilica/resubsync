// Runs the page's engine on real speech: node --test web/
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import test from "node:test";
import { start } from "./engine.js";
import { zip } from "./zip.js";

const data = new URL("../tests/data/", import.meta.url);
const module = new WebAssembly.Module(fs.readFileSync(new URL("resubsync.wasm", import.meta.url)));
const published = fs.readFileSync(new URL("tears-of-steel.srt", data), "utf8");

const stamp = (ms) => new Date(ms).toISOString().slice(11, 23).replace(".", ",");
const moved = (seconds) =>
  published.replace(/\d\d:\d\d:\d\d,\d{3}/g, (time) =>
    stamp(Date.parse(`1970-01-01T${time.replace(",", ".")}Z`) + seconds * 1000),
  );

/** @param gap adds that many empty bytes at byte `at`, as in a long film */
async function sync(video, text, { bytes = fs.readFileSync(new URL(video, data)), at, gap = 0 } = {}) {
  const free = Buffer.from([0, 0, 0, 1, ...Buffer.from("free"), 0, 0, 0, 0, 0, 0, 0, 0]);
  free.writeBigUInt64BE(BigInt(gap), 8);
  const parts = [
    [bytes.subarray(0, at), 0],
    [free, at],
    [bytes.subarray(at), at + gap],
  ];
  const size = bytes.length + gap;
  const engine = await start(module, (offset, to) => {
    to.fill(0);
    for (const [part, from] of gap ? parts : [[bytes, 0]]) {
      const start = Math.max(offset, from);
      const end = Math.min(offset + to.length, from + part.length);
      if (start < end) to.set(part.subarray(start - from, end - from), start - offset);
    }
    return Math.max(0, Math.min(to.length, size - offset));
  });
  const open = () => engine.open(size, video.split(".").pop());
  engine.begin(open());
  engine.subtitle(new TextEncoder().encode(text));
  for (;;) {
    const fit = engine.decide();
    if (fit) return { fit, text: new TextDecoder().decode(engine.rewrite()) };
    open();
    const runs = engine.nextPass().flatMap((window) => [...engine.listen(window)]);
    engine.learn(new Float32Array(runs));
  }
}

for (const video of ["tears-of-steel.m4a", "tears-of-steel.webm"]) {
  test(`moves a late subtitle back to the speech of ${video}`, async () => {
    const { fit, text } = await sync(video, moved(7.3));
    assert.equal(fit.inSync, false);
    assert.equal(fit.offsets.length, 1);
    assert.ok(Math.abs(fit.offsets[0][1] + 7.3) < 0.3, JSON.stringify(fit));
    assert.equal(text, moved(7.3 + Math.round(fit.offsets[0][1] * 1000) / 1000));
  });
}

test("reads a WebM of more than 4 GB", async () => {
  // The place 4 GB before the end lies in the middle of the sound.
  const at = fs.statSync(new URL("tears-of-steel.webm", data)).size;
  const { fit } = await sync("tears-of-steel.webm", moved(7.3), { at, gap: 2 ** 32 - at / 2 });
  assert.ok(Math.abs(fit.offsets[0][1] + 7.3) < 0.3, JSON.stringify(fit));
});

test("moves more than 2 GB within an MP4", async () => {
  const gap = 2_500_000_000;
  const bytes = fs.readFileSync(new URL("tears-of-steel.m4a", data));
  const table = bytes.indexOf("stco") + 8;
  for (let i = 1; i <= bytes.readUInt32BE(table); i++) {
    bytes.writeUInt32BE(bytes.readUInt32BE(table + 4 * i) + gap, table + 4 * i);
  }
  const at = bytes.readUInt32BE(0);
  const { fit } = await sync("tears-of-steel.m4a", moved(7.3), { bytes, at, gap });
  assert.ok(Math.abs(fit.offsets[0][1] + 7.3) < 0.3, JSON.stringify(fit));
});

test("finds the video for each subtitle", async () => {
  const engine = await start(module, () => 0);
  const videos = ["a/Show S01E01.mkv", "a/Show S01E02.mkv", "b/쇼 1화.mkv", "b/쇼 2화.mkv"];
  const subtitles = ["a/show 1x02.srt", "b/02.smi", "a/other.srt"];
  assert.deepEqual(engine.pair(videos, subtitles), [1, 3, -1]);
});

test("goes by the subtitle inside where nobody speaks", async () => {
  const engine = await start(module, () => 0);
  const cues = [...published.matchAll(/(\S+) --> (\S+)/g)]
    .flatMap(([, ...times]) => times)
    .map((time) => Date.parse(`1970-01-01T${time.replace(",", ".")}Z`) / 1000);
  engine.begin({ seconds: 700, cues });
  engine.subtitle(new TextEncoder().encode(moved(7.3)));
  assert.equal(engine.decide(), null);
  const silence = engine.nextPass().flatMap((window) => [window * 1250, 1250, ...Array(1250).fill(0)]);
  engine.learn(new Float32Array(silence));
  const fit = engine.decide();
  assert.ok(fit.bySubtitle && Math.abs(fit.offsets[0][1] + 7.3) < 0.02, JSON.stringify(fit));
});

test("packs subtitles into an archive", async () => {
  const files = { "한글/가.smi": "하나", "b.srt": published };
  const packed = zip(Object.entries(files).map(([path, text]) => [path, Buffer.from(text)]));
  const path = `${fs.mkdtempSync(`${os.tmpdir()}/zip-`)}/all.zip`;
  fs.writeFileSync(path, Buffer.from(await packed.arrayBuffer()));
  execFileSync("unzip", ["-tq", path]);
  assert.equal(execFileSync("unzip", ["-p", path, "b.srt"], { encoding: "utf8" }), published);
});

test("hears speech in every container", async () => {
  for (const clip of ["mp3.avi", "aac.ts", "mp2.mpg", "surround.mp4", "extras.mkv"]) {
    const bytes = fs.readFileSync(new URL(`clips/${clip}`, data));
    const engine = await start(module, (offset, to) => {
      const part = bytes.subarray(offset, offset + to.length);
      to.set(part);
      return part.length;
    });
    assert.ok(engine.open(bytes.length, "").seconds > 5, clip);
    const [, count, ...scores] = engine.listen(0);
    assert.ok(count > 300 && scores.filter((score) => score > 0.5).length > 100, clip);
  }
});

test("leaves a subtitle that is in sync alone", async () => {
  assert.equal((await sync("tears-of-steel.m4a", published)).fit.inSync, true);
});

test("refuses a subtitle that has nothing to do with the video", async () => {
  let time = 0;
  const cue = (_, i) => {
    time += 2000 + ((i * 7919) % 5000);
    return `${i + 1}\n${stamp(time)} --> ${stamp(time + 1500)}\nLine\n`;
  };
  await assert.rejects(sync("tears-of-steel.m4a", Array.from({ length: 90 }, cue).join("\n")), {
    message: /no reliable match/,
  });
});

test("explains what it cannot read", async () => {
  await assert.rejects(sync("tears-of-steel.srt", published), { message: /container/ });
  await assert.rejects(sync("tears-of-steel.m4a", "hello"), { message: /no cues/ });
});
