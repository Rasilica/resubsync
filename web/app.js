import { dropped } from "./dropped.js";
import { start } from "./engine.js";
import { LATE, example } from "./example.js";
import { Film, STEP, engine } from "./film.js";
import { Strip } from "./strip.js";
import { explain, language, text } from "./text.js";
import { zip } from "./zip.js";

const SUBTITLES = /\.(srt|smi|sami|ass|ssa|vtt)$/i;
const VIDEOS = /\.(mkv|mka|webm|mp4|m4v|m4a|mov|avi|ts|m2ts|mts|tp|mpe?g|vob|wmv|mp3|flac|ogg|wav)$/i;
/** Seconds of video to show at once. */
const VIEW = 60;

const $ = (id) => document.getElementById(id);
const [seek, slider] = [$("seek"), $("seek").querySelector("input")];
const strip = new Strip($("strip"));
/** What the user has given, each file with its path, and the film that is open. */
const given = { videos: [], subtitles: [], film: null, isDone: false };
/** Tells the current attempt from earlier ones. */
let attempt = 0;

function translate() {
  document.documentElement.lang = language;
  document.title = text.page;
  for (const element of document.querySelectorAll("[data-text]")) {
    element.textContent = text[element.dataset.text];
  }
  $("strip").setAttribute("aria-label", text.strip);
  $("language").textContent = text.other.name;
  for (const name of ["lang", "hreflang"]) $("language").setAttribute(name, text.other.code);
  $("language").href = new URL(text.other.path, import.meta.url);
  const linked = (part) => {
    if (typeof part === "string") return part;
    return Object.assign(document.createElement("a"), { textContent: part[0], href: part[1] });
  };
  const facts = text.facts.flatMap(([name, body]) => {
    const [term, details] = ["dt", "dd"].map((tag) => document.createElement(tag));
    term.textContent = name;
    details.append(...[body].flat().map((part) => linked(part)));
    return [term, details];
  });
  $("facts").replaceChildren(...facts);
}

function say(status, { details = [], isError = false } = {}) {
  $("film").classList.toggle("failed", isError);
  $("status").textContent = status;
  $("details").replaceChildren(
    ...details.map((line) => Object.assign(document.createElement("li"), { textContent: line })),
  );
  const [hasVideo, hasSubtitle] = [given.videos.length > 0, given.subtitles.length > 0];
  const missing = hasVideo ? text.chooseSubtitle : hasSubtitle ? text.chooseVideo : text.choose;
  const isWaiting = !hasVideo || !hasSubtitle;
  $("choose").textContent = isWaiting ? missing : text.chooseNext;
  $("choose").classList.toggle("next", isWaiting || isError);
}

function showExample() {
  const before = example.after.map((time) => time + LATE);
  Object.assign(strip, example, { before, from: 0, hasClock: false });
  $("caption").textContent = text.example;
  strip.set(false);
}

/** Hides what belongs to an earlier result. */
function clear() {
  for (const element of [$("save"), $("compare"), $("list"), seek]) element.hidden = true;
  $("compare").setAttribute("aria-pressed", "false");
  for (const link of document.querySelectorAll("a[download]")) URL.revokeObjectURL(link.href);
  $("list").replaceChildren();
  $("save").removeAttribute("href");
  $("save").textContent = text.save;
}

const isSubtitle = ({ file }) => SUBTITLES.test(file.name);
const isVideo = ({ file }) => VIDEOS.test(file.name) || /^(video|audio)\//.test(file.type);

/** @param received each file with its path, which tells the files of a series apart */
function add(received) {
  // Names from macOS can spell the same letters in another way than those from Windows.
  const files = received
    .map(({ file, path }) => ({ file, path: path.normalize() }))
    .sort((a, b) => a.path.localeCompare(b.path, language, { numeric: true }));
  const subtitles = files.filter(isSubtitle);
  const videos = files.filter((f) => !isSubtitle(f) && isVideo(f));
  const other = files.find((f) => !isSubtitle(f) && !isVideo(f));
  if (other && !(videos.length && subtitles.length)) {
    return say(text.unknown(other.file.name), { isError: true });
  }
  if (!files.length) return;

  attempt++;
  // Anything still running belongs to the files before.
  if (videos.length || !given.isDone) closeFilm();
  if (videos.length && given.isDone) given.subtitles = [];
  if (videos.length) given.videos = videos;
  if (subtitles.length) given.subtitles = subtitles;
  given.isDone = false;
  clear();
  const names = (list) => list.map(({ file }) => file.name);
  if (!given.subtitles.length) {
    say(text.needSubtitle(names(given.videos)));
  } else if (!given.videos.length) {
    say(text.needVideo(names(given.subtitles)));
  } else if (given.videos.length === 1 && given.subtitles.length === 1) {
    run(attempt);
  } else {
    runAll(attempt);
  }
}

function closeFilm() {
  given.film?.close();
  given.film = null;
}

/** The video, opened unless it is open already. */
async function open({ file }) {
  if (given.film?.file === file) return given.film;
  closeFilm();
  given.film = new Film(file);
  const { film } = given;
  await film.open();
  return film;
}

async function match(film, { file }) {
  return film.match(new Uint8Array(await file.arrayBuffer()), (before) => {
    strip.before = before;
    strip.draw();
  });
}

async function run(own) {
  const isCurrent = () => own === attempt;
  const [subtitle] = given.subtitles;
  try {
    if (!given.film) say(text.opening);
    const film = await open(given.videos[0]);
    if (!isCurrent()) return;
    showListening(film, text.heard);
    const result = await match(film, subtitle);
    if (!isCurrent()) return;
    film.onheard = () => strip.draw();
    given.isDone = true;
    showResult(film, subtitle, result);
  } catch (error) {
    if (!isCurrent()) return;
    closeFilm();
    given.isDone = true;
    showExample();
    say(explain(error), { isError: true });
  }
}

/** Corrects several subtitles, one after the other, and lists what became of each. */
async function runAll(own) {
  const isCurrent = () => own === attempt;
  const { videos, subtitles } = given;
  say(text.opening);
  let owners;
  try {
    owners = await pair(videos, subtitles);
  } catch (error) {
    if (isCurrent()) say(explain(error), { isError: true });
    return;
  }
  if (!isCurrent()) return;
  const jobs = subtitles
    .map((subtitle, i) => ({ subtitle, video: videos[owners[i]], ...addRow(subtitle) }))
    // Subtitles of one video follow each other, so that it is heard only once.
    .sort((a, b) => videos.indexOf(a.video) - videos.indexOf(b.video));
  $("list").hidden = false;
  const [outputs, counts] = [[], { fixed: 0, inSync: 0, failed: 0 }];
  for (const [i, job] of jobs.entries()) {
    const heard = (percent) => text.heardOf(i + 1, jobs.length, percent);
    const { state, words, output } = await correct(job, heard, isCurrent);
    if (!isCurrent()) return;
    counts[state]++;
    job.tell(words, state);
    if (state !== "fixed") continue;
    outputs.push([synced(job.subtitle.path), output]);
    job.offer(output);
  }
  closeFilm();
  given.isDone = true;
  say(text.finished(counts), { isError: counts.failed === jobs.length });
  if (outputs.length < 2) return;
  $("save").textContent = text.saveAll;
  $("save").download = "subtitles.zip";
  $("save").href = URL.createObjectURL(zip(outputs));
  $("save").hidden = false;
}

/** What became of one subtitle among several. */
async function correct({ subtitle, video, tell }, heard, isCurrent) {
  if (!video) return { state: "failed", words: text.noPair };
  tell(text.working, "working");
  try {
    const film = await open(video);
    if (!isCurrent()) return {};
    showListening(film, heard);
    $("caption").textContent = video.file.name;
    const { fit, before, after, output } = await match(film, subtitle);
    if (!isCurrent()) return {};
    Object.assign(strip, { before, after });
    strip.slide(true);
    const [result] = describe(fit, before);
    const doubts = fit.doubts.map(([from, to]) => text.doubt(from, to));
    return { state: fit.inSync ? "inSync" : "fixed", words: [result, ...doubts].join(" "), output };
  } catch (error) {
    if (isCurrent()) closeFilm();
    return { state: "failed", words: explain(error, { isShort: true }) };
  }
}

/** The index of the video for each subtitle, or -1. */
async function pair(videos, subtitles) {
  if (videos.length === 1) return subtitles.map(() => 0);
  const paths = (files) => files.map(({ path }) => path);
  return (await start(await engine(), () => 0)).pair(paths(videos), paths(subtitles));
}

/** A line for one subtitle, and how to change what it says. */
function addRow({ path }) {
  const row = document.createElement("li");
  const part = (tag, content) =>
    Object.assign(document.createElement(tag), { textContent: content });
  const [name, result] = [part("b", path), part("span", text.waiting)];
  row.append(name, result);
  $("list").append(row);
  return {
    tell(content, state = "") {
      row.className = state;
      result.textContent = content;
    },
    offer(output) {
      const link = part("a", text.saveOne);
      link.download = synced(path.split("/").pop());
      link.href = URL.createObjectURL(new Blob([output]));
      link.setAttribute("aria-label", `${text.saveOne}: ${link.download}`);
      row.append(link);
    },
  };
}

const synced = (path) => path.replace(/([^.]+)$/, "synced.$1");

function showListening(film, tell) {
  Object.assign(strip, { scores: film.scores, step: STEP, before: [], after: [] });
  Object.assign(strip, { from: 0, span: film.seconds, hasClock: false });
  $("caption").textContent = "";
  strip.set(false);
  film.onheard = () => {
    const heard = film.scores.reduce((count, score) => count + !Number.isNaN(score), 0);
    say(tell(Math.min(100, Math.round((heard / film.scores.length) * 100))));
    strip.draw();
  };
}

function showResult(film, subtitle, { fit, before, after, output }) {
  say(...describe(fit, before));
  Object.assign(strip, { before, after, span: Math.min(VIEW, film.seconds), hasClock: true });
  slider.max = Math.max(0, Math.floor(film.seconds - strip.span));
  slider.value = busiest(after, strip.span);
  seek.hidden = slider.max === "0";
  strip.set(fit.inSync);
  look(film);
  if (fit.inSync) return;
  strip.slide(true);
  $("save").download = synced(subtitle.file.name);
  $("save").href = URL.createObjectURL(new Blob([output]));
  for (const element of [$("save"), $("compare")]) element.hidden = false;
}

/** The result in words. */
function describe(fit, cues) {
  const details = [
    ...(fit.bySubtitle ? [text.bySubtitle] : []),
    ...fit.doubts.map(([from, to]) => text.doubt(from, to)),
  ];
  if (fit.inSync) return [text.inSync, { details }];
  const moved = fit.offsets.filter(([, offset]) => offset !== null);
  const [[, shift]] = moved;
  if (moved.length === 1 && fit.ratio !== 1) return [text.speed, { details }];
  if (moved.length === 1) {
    const seconds = Math.abs(shift).toFixed(1);
    return [shift < 0 ? text.late(seconds) : text.early(seconds), { details }];
  }
  const lines = moved.map(([start, offset], i) =>
    text.part(i ? start * fit.ratio + offset : 0, start * (fit.ratio - 1) + offset),
  );
  const isHidden = (time) => fit.offsets.findLast(([start]) => start <= time)?.[1] === null;
  const hidden = cues.filter((time, i) => i % 2 === 0 && isHidden(time)).length;
  return [
    text.parts(moved.length),
    { details: [...lines, ...(hidden ? [text.hidden(hidden)] : []), ...details] },
  ];
}

/** Where the most subtitles start within `span` seconds. */
function busiest(cues, span) {
  const starts = cues.filter((_, i) => i % 2 === 0).sort();
  let [best, most, last] = [0, 0, 0];
  starts.forEach((start, first) => {
    while (last < starts.length && starts[last] < start + span) last++;
    if (last - first > most) [best, most] = [start, last - first];
  });
  return Math.max(0, Math.floor(best) - 1);
}

/** Shows the part that the slider points to. */
function look(film) {
  strip.from = Number(slider.value);
  strip.draw();
  film.fill(strip.from, strip.from + strip.span).catch((error) => console.error(error));
}

translate();
showExample();
say(text.idle);
setTimeout(() => attempt || strip.slide(true), 900);

const withPath = (file) => ({ file, path: file.name });

$("choose").addEventListener("click", () => $("files").click());
$("files").addEventListener("change", ({ target }) => {
  add([...target.files].map(withPath));
  // Lets the same file be chosen again.
  target.value = "";
});
$("compare").addEventListener("click", ({ currentTarget }) => {
  const isBefore = currentTarget.getAttribute("aria-pressed") !== "true";
  currentTarget.setAttribute("aria-pressed", isBefore);
  strip.slide(!isBefore);
});
slider.addEventListener("input", () => given.film && look(given.film));

for (const name of ["dragenter", "dragover", "dragleave", "drop"]) {
  addEventListener(name, (event) => {
    event.preventDefault();
    const isLeaving = name === "drop" || (name === "dragleave" && !event.relatedTarget);
    $("film").classList.toggle("over", !isLeaving);
    if (name === "drop") take(event.dataTransfer.items);
  });
}

async function take(items) {
  const isNew = (name) => !/\.synced\.[^.]+$/i.test(name);
  try {
    const files = await dropped(
      items,
      (name) => (SUBTITLES.test(name) && isNew(name)) || VIDEOS.test(name),
    );
    if (files.length) add(files);
    else say(text.empty, { isError: true });
  } catch (error) {
    say(explain(error), { isError: true });
  }
}
