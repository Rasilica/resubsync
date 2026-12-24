import { LATE, example } from "./example.js";
import { Film, STEP } from "./film.js";
import { Strip } from "./strip.js";
import { explain, language, text } from "./text.js";

const SUBTITLES = /\.(srt|smi|sami|ass|ssa|vtt)$/i;
const VIDEOS = /\.(mkv|mka|webm|mp4|m4v|m4a|mov|avi|ts|m2ts|mts|tp|mpe?g|vob|wmv|mp3|flac|ogg|wav)$/i;
/** Seconds of video to show at once. */
const VIEW = 60;

const $ = (id) => document.getElementById(id);
const [seek, slider] = [$("seek"), $("seek").querySelector("input")];
const strip = new Strip($("strip"));
/** What the user has given, and the film once it is open. */
const given = { video: null, subtitle: null, film: null, isDone: false };
/** Tells the current attempt from earlier ones. */
let attempt = 0;

function translate() {
  document.documentElement.lang = language;
  for (const element of document.querySelectorAll("[data-text]")) {
    element.textContent = text[element.dataset.text];
  }
  $("strip").setAttribute("aria-label", text.strip);
  $("language").textContent = text.other.name;
  for (const name of ["lang", "hreflang"]) $("language").setAttribute(name, text.other.code);
  $("language").href = `?lang=${text.other.code}`;
  const linked = (part) => {
    if (typeof part === "string") return part;
    return Object.assign(document.createElement("a"), { textContent: part[0], href: part[1] });
  };
  for (const [name, body] of text.facts) {
    const [term, details] = ["dt", "dd"].map((tag) => document.createElement(tag));
    term.textContent = name;
    details.append(...[body].flat().map((part) => linked(part)));
    $("facts").append(term, details);
  }
}

function say(status, { details = [], isError = false } = {}) {
  $("film").classList.toggle("failed", isError);
  $("status").textContent = status;
  $("details").replaceChildren(
    ...details.map((line) => Object.assign(document.createElement("li"), { textContent: line })),
  );
  const { video, subtitle } = given;
  const missing = video ? text.chooseSubtitle : subtitle ? text.chooseVideo : text.choose;
  const isWaiting = !video || !subtitle;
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
  for (const element of [$("save"), $("compare"), seek]) element.hidden = true;
  $("compare").setAttribute("aria-pressed", "false");
  if ($("save").href) URL.revokeObjectURL($("save").href);
  $("save").removeAttribute("href");
}

function add(files) {
  const subtitles = files.filter((f) => SUBTITLES.test(f.name));
  const videos = files.filter((f) => VIDEOS.test(f.name) || /^(video|audio)\//.test(f.type));
  const other = files.find((f) => !subtitles.includes(f) && !videos.includes(f));
  if (other) return say(text.unknown(other.name), { isError: true });
  if (videos.length > 1 || subtitles.length > 1) return say(text.oneEach, { isError: true });
  if (!files.length) return;

  attempt++;
  // Anything still running belongs to the files before.
  if (videos.length || !given.isDone) {
    given.film?.close();
    given.film = null;
  }
  if (videos.length && given.isDone) given.subtitle = null;
  given.video = videos[0] ?? given.video;
  given.subtitle = subtitles[0] ?? given.subtitle;
  given.isDone = false;
  clear();
  if (!given.subtitle) {
    say(text.needSubtitle(given.video.name));
  } else if (!given.video) {
    say(text.needVideo(given.subtitle.name));
  } else {
    run(attempt);
  }
}

async function run(own) {
  const isCurrent = () => own === attempt;
  try {
    if (!given.film) {
      say(text.opening);
      given.film = new Film(given.video);
      await given.film.open();
      if (!isCurrent()) return;
    }
    const { film, subtitle } = given;
    showListening(film);
    const bytes = new Uint8Array(await subtitle.arrayBuffer());
    const result = await film.match(bytes, (before) => {
      strip.before = before;
      strip.draw();
    });
    if (!isCurrent()) return;
    film.onheard = () => strip.draw();
    given.isDone = true;
    showResult(film, subtitle, result);
  } catch (error) {
    if (!isCurrent()) return;
    given.film?.close();
    given.film = null;
    given.isDone = true;
    showExample();
    say(explain(`${error.name}: ${error.message}`), { isError: true });
  }
}

function showListening(film) {
  Object.assign(strip, { scores: film.scores, step: STEP, before: [], after: [] });
  Object.assign(strip, { from: 0, span: film.seconds, hasClock: false });
  $("caption").textContent = "";
  strip.set(false);
  film.onheard = () => {
    const heard = film.scores.reduce((count, score) => count + !Number.isNaN(score), 0);
    say(text.heard(Math.min(100, Math.round((heard / film.scores.length) * 100))));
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
  const extension = subtitle.name.split(".").pop();
  $("save").download = subtitle.name.replace(/[^.]+$/, `synced.${extension}`);
  $("save").href = URL.createObjectURL(new Blob([output]));
  for (const element of [$("save"), $("compare")]) element.hidden = false;
}

/** The result in words. */
function describe(fit, cues) {
  const details = fit.doubts.map(([from, to]) => text.doubt(from, to));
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

$("choose").addEventListener("click", () => $("files").click());
$("files").addEventListener("change", ({ target }) => {
  add([...target.files]);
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
    if (name === "drop") add([...event.dataTransfer.files]);
  });
}
