// Runs the page's engine on real speech: node --test web/
import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import { start } from "./engine.js";

const data = new URL("../tests/data/", import.meta.url);
const module = new WebAssembly.Module(fs.readFileSync(new URL("resubsync.wasm", import.meta.url)));
const published = fs.readFileSync(new URL("tears-of-steel.srt", data), "utf8");

const stamp = (ms) => new Date(ms).toISOString().slice(11, 23).replace(".", ",");
const moved = (seconds) =>
  published.replace(/\d\d:\d\d:\d\d,\d{3}/g, (time) =>
    stamp(Date.parse(`1970-01-01T${time.replace(",", ".")}Z`) + seconds * 1000),
  );

/** Zeros follow the video when `size` is more than its own. */
async function sync(video, text, size) {
  const bytes = fs.readFileSync(new URL(video, data));
  const engine = await start(module, (offset, to) => {
    to.fill(0).set(bytes.subarray(offset, offset + to.length));
    return Math.min(to.length, (size ?? bytes.length) - offset);
  });
  const open = () => engine.open(size ?? bytes.length, video.split(".").pop());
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

test("reads a video of more than 4 GB", async () => {
  const { fit } = await sync("tears-of-steel.webm", moved(7.3), 5e9);
  assert.ok(Math.abs(fit.offsets[0][1] + 7.3) < 0.3, JSON.stringify(fit));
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
