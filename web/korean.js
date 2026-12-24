// Writes web/ko/index.html, so that search engines and link previews find the page in Korean.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";

// text.js expects a page around it.
Object.assign(globalThis, {
  location: { search: "?lang=ko" },
  document: { documentElement: {} },
  matchMedia: () => ({}),
});
const { texts } = await import("./text.js");
const { en, ko } = texts;

const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;");
const link = (part) =>
  typeof part === "string" ? escape(part) : `<a href="${part[1]}">${escape(part[0])}</a>`;
const facts = ko.facts
  .map(([name, body]) => `<dt>${escape(name)}</dt><dd>${[body].flat().map(link).join("")}</dd>`)
  .join("\n");

const changes = [
  ['<html lang="en">', '<html lang="ko">'],
  [en.page, escape(ko.page)],
  [en.about, escape(ko.about)],
  ['rel="canonical" href="https://rasilica.github.io/resubsync/"', 'rel="canonical" href="https://rasilica.github.io/resubsync/ko/"'],
  ['property="og:url" content="https://rasilica.github.io/resubsync/"', 'property="og:url" content="https://rasilica.github.io/resubsync/ko/"'],
  ["resubsync/preview.png", "resubsync/preview-ko.png"],
  ['href="style.css"', 'href="../style.css"'],
  ['src="app.js"', 'src="../app.js"'],
  ['href="THIRD-PARTY.txt"', 'href="../THIRD-PARTY.txt"'],
  ['href="ko/" hreflang="ko" lang="ko">한국어', 'href="../?lang=en" hreflang="en" lang="en">English'],
  ['id="facts"></dl>', `id="facts">\n${facts}\n</dl>`],
];
const read = (name) => readFileSync(new URL(name, import.meta.url), "utf8");
const translated = changes.reduce((html, [from, to]) => {
  if (!html.includes(from)) throw new Error(`index.html no longer has: ${from}`);
  return html.replaceAll(from, () => to);
}, read("index.html"));
const page = translated.replace(
  /(<\w+[^>]*data-text="(\w+)"[^>]*>)[^<]*/g,
  (_, tag, key) => tag + escape(ko[key]),
);
mkdirSync(new URL("ko/", import.meta.url), { recursive: true });
writeFileSync(new URL("ko/index.html", import.meta.url), page);
