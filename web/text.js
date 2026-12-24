// Everything the page says, in each language.
import { clock } from "./strip.js";

const GITHUB = "https://github.com/Rasilica/resubsync";

const en = {
  other: { code: "ko", name: "한국어", path: "ko/" },
  page: "Fix out-of-sync subtitles in your browser | resubsync",
  about: "Add a video and its subtitle and get the subtitle back in sync. Free, nothing to install, and no file leaves your device.",
  title: "Subtitles, back on the voices",
  lead: "Add a video and its subtitle, and get the subtitle back in sync. Both files stay on this device.",
  voice: "Voices",
  cues: "Subtitles",
  example: "Example",
  strip: "Voices in the video above, subtitles below",
  seek: "Look at another part",
  save: "Save the subtitle",
  saveOne: "Save",
  saveAll: "Save all",
  compare: "Show how it was",
  choose: "Choose a video and a subtitle",
  chooseSubtitle: "Choose the subtitle",
  chooseVideo: "Choose the video",
  chooseNext: "Choose other files",
  idle: "Drop a video and its subtitle here, or the folder of a whole series.",
  needSubtitle: ({ 0: video, length }) =>
    length > 1 ? `Got ${length} videos. Now add their subtitles.` : `Got ${video}. Now add its subtitle.`,
  needVideo: ({ 0: subtitle, length }) =>
    length > 1 ? `Got ${length} subtitles. Now add the videos.` : `Got ${subtitle}. Now add the video.`,
  opening: "Opening the video.",
  heard: (percent) => `Listening for voices. ${percent}% of the video heard.`,
  heardOf: (number, count, percent) =>
    `Subtitle ${number} of ${count}. Listening for voices, ${percent}% of the video heard.`,
  waiting: "Waiting",
  working: "Listening for voices",
  finished: ({ fixed, inSync, failed }) =>
    [
      `${fixed} of ${fixed + inSync + failed} subtitles were corrected.`,
      ...(inSync ? [`${inSync} already fitted.`] : []),
      ...(failed ? [`${failed} could not be matched.`] : []),
    ].join(" "),
  inSync: "This subtitle already fits the voices. There is nothing to correct.",
  late: (seconds) => `The subtitle was ${seconds} seconds late. It now comes that much earlier.`,
  early: (seconds) => `The subtitle was ${seconds} seconds early. It now comes that much later.`,
  speed: "The subtitle ran at another speed than the video. Its speed and its start now fit.",
  parts: (count) =>
    `Scenes were cut or added in this video, so the subtitle was corrected in ${count} parts.`,
  part: (from, shift) =>
    `From ${clock(from)}: ${Math.abs(shift).toFixed(1)} seconds ${shift < 0 ? "earlier" : "later"}`,
  hidden: (count) => `${count} lines of a scene that this video lacks no longer show.`,
  doubt: (from, to) => `Not sure about ${clock(from)} to ${clock(to)}. Please check it in the video.`,
  bySubtitle: "The voices alone were not clear enough, so the subtitle inside the video was used as a guide.",
  empty: "There is no video or subtitle in this folder.",
  noPair: "No video has the same name or episode number.",
  noPlace: "No place in the video fits it, so nothing was changed.",
  unknown: (name) =>
    `${name} is neither a video nor a subtitle this page knows. Subtitles can be SRT, SMI, ASS, SSA or VTT.`,
  noMatch:
    "No place in this video fits the subtitle, so nothing was changed. It may belong to another video. Videos under ten minutes or with little dialogue often cannot be matched.",
  noCues: "No times were found in this subtitle. It should be an SRT, SMI, ASS, SSA or VTT file.",
  badContainer: "This file cannot be read as a video. It should be an undamaged MKV, WebM, MP4, MOV, AVI, TS or MPG file.",
  badCodec:
    "The sound of this video is in a format that cannot be read here, such as WMA. The command line program can read it when FFmpeg is installed.",
  noSound: "There is no sound to listen to in this video.",
  oldBrowser: "This browser is too old for this page. Please update it or try another one.",
  broken: (reason) => `Reading stopped before the end. The file may be damaged. (${reason})`,
  facts: [
    ["Videos", "MKV, WebM, MP4, MOV, AVI, TS, M2TS and MPG of any size, with AAC, AC-3, E-AC-3, DTS, TrueHD, Opus, MP3, MP2, FLAC, Vorbis, ALAC or PCM sound."],
    ["Subtitles", "SRT, SMI, ASS, SSA and VTT. Only the times change. The text can be in any language."],
    [
      "What it corrects",
      "Subtitles that are up to ten minutes early or late, that drift because of another frame rate, or that were made for a version with other scenes or ad breaks.",
    ],
    [
      "What it cannot do",
      "It compares when people speak, so films with little dialogue and videos under ten minutes often cannot be matched, unless an MKV has a subtitle inside that fits. Look through the result before you replace the original.",
    ],
    [
      "A whole series",
      ["Add all videos and subtitles together, or drop their folder. They are paired by name and episode number, and the corrected ones can be saved as one ZIP file. The ", ["command line program", GITHUB], " does the same without a browser."],
    ],
    [
      "Where files go",
      "Nowhere. The page has no server behind it, and its security policy tells the browser to block every transfer to another address.",
    ],
  ],
  made: "Written by Claude, an AI model, and directed by a person.",
  licenses: "Licenses of the parts used",
  credit: "The example is from Tears of Steel, (CC) Blender Foundation.",
};

const ko = {
  other: { code: "en", name: "English", path: "?lang=en" },
  page: "자막 싱크 맞추기 (설치 없이 브라우저에서) | resubsync",
  about: "영상과 자막을 넣으면 어긋난 자막 싱크를 자동으로 맞춥니다. 무료이고 설치할 필요가 없으며, 파일은 내 기기 밖으로 나가지 않습니다.",
  title: "어긋난 자막을 목소리에 맞춥니다",
  lead: "영상과 자막을 함께 넣으면 싱크를 맞춘 자막을 돌려드립니다. 두 파일은 이 기기에서만 처리하고 어디로도 보내지 않습니다.",
  voice: "목소리",
  cues: "자막",
  example: "예시",
  strip: "위쪽은 영상 속 목소리, 아래쪽은 자막",
  seek: "다른 부분 보기",
  save: "맞춘 자막 저장",
  saveOne: "저장",
  saveAll: "모두 저장",
  compare: "고치기 전 보기",
  choose: "영상과 자막 고르기",
  chooseSubtitle: "자막 고르기",
  chooseVideo: "영상 고르기",
  chooseNext: "다른 파일 고르기",
  idle: "영상과 자막을 여기에 끌어다 놓으세요. 시리즈가 든 폴더를 통째로 놓아도 됩니다.",
  needSubtitle: ({ 0: video, length }) =>
    length > 1
      ? `영상 ${length}개를 받았습니다. 이제 자막을 넣어 주세요.`
      : `영상을 받았습니다(${video}). 이제 자막을 넣어 주세요.`,
  needVideo: ({ 0: subtitle, length }) =>
    length > 1
      ? `자막 ${length}개를 받았습니다. 이제 영상을 넣어 주세요.`
      : `자막을 받았습니다(${subtitle}). 이제 영상을 넣어 주세요.`,
  opening: "영상을 여는 중입니다.",
  heard: (percent) => `목소리를 찾고 있습니다. 영상의 ${percent}%를 들었습니다.`,
  heardOf: (number, count, percent) =>
    `자막 ${count}개 중 ${number}번째를 맞추고 있습니다. 영상의 ${percent}%를 들었습니다.`,
  waiting: "기다리는 중",
  working: "맞추는 중",
  finished: ({ fixed, inSync, failed }) =>
    [
      `자막 ${fixed + inSync + failed}개 중 ${fixed}개를 맞췄습니다.`,
      ...(inSync ? [`${inSync}개는 이미 잘 맞는 자막입니다.`] : []),
      ...(failed ? [`${failed}개는 맞추지 못했습니다.`] : []),
    ].join(" "),
  inSync: "이미 목소리와 잘 맞는 자막입니다. 고칠 것이 없습니다.",
  late: (seconds) => `자막이 ${seconds}초 늦게 나오고 있어서 그만큼 앞당겼습니다.`,
  early: (seconds) => `자막이 ${seconds}초 빨리 나오고 있어서 그만큼 늦췄습니다.`,
  speed: "자막과 영상의 빠르기가 달랐습니다. 빠르기와 시작 위치를 모두 맞췄습니다.",
  parts: (count) => `영상에 빠지거나 추가된 장면이 있어서 자막을 ${count}개 구간으로 나누어 맞췄습니다.`,
  part: (from, shift) =>
    `${clock(from)}부터 ${Math.abs(shift).toFixed(1)}초 ${shift < 0 ? "앞당김" : "늦춤"}`,
  hidden: (count) => `이 영상에 없는 장면의 자막 ${count}줄은 보이지 않게 했습니다.`,
  doubt: (from, to) =>
    `${clock(from)}부터 ${clock(to)}까지는 맞는지 확실하지 않습니다. 영상에서 확인해 주세요.`,
  bySubtitle: "목소리만으로는 확실하지 않아서, 영상 안에 들어 있는 자막을 기준으로 맞췄습니다.",
  empty: "이 폴더에는 영상이나 자막이 없습니다.",
  noPair: "이름이나 회차가 같은 영상이 없습니다.",
  noPlace: "영상에서 맞는 위치를 찾지 못해 바꾸지 않았습니다.",
  unknown: (name) =>
    `${name}은(는) 이 페이지에서 읽을 수 있는 영상이나 자막이 아닙니다. 자막은 SRT, SMI, ASS, SSA, VTT를 읽습니다.`,
  noMatch:
    "이 영상에서 자막과 맞는 위치를 찾지 못해 아무것도 바꾸지 않았습니다. 다른 영상의 자막일 수 있습니다. 10분이 안 되거나 대사가 적은 영상도 찾지 못할 때가 많습니다.",
  noCues: "이 자막에서 시간 정보를 찾지 못했습니다. SRT, SMI, ASS, SSA, VTT 파일인지 확인해 주세요.",
  badContainer: "이 파일은 영상으로 읽을 수 없습니다. 손상되지 않은 MKV, WebM, MP4, MOV, AVI, TS, MPG 파일인지 확인해 주세요.",
  badCodec:
    "WMA처럼 이 페이지에서 읽을 수 없는 형식의 소리가 들어 있습니다. FFmpeg를 설치하고 명령줄 프로그램을 쓰면 읽을 수 있습니다.",
  noSound: "이 영상에는 들을 수 있는 소리가 없습니다.",
  oldBrowser: "브라우저가 오래되어 이 페이지를 쓸 수 없습니다. 브라우저를 업데이트하거나 다른 브라우저를 써 주세요.",
  broken: (reason) => `영상을 읽다가 멈췄습니다. 파일이 손상되었을 수 있습니다. (${reason})`,
  facts: [
    ["영상", "MKV, WebM, MP4, MOV, AVI, TS, M2TS, MPG를 크기 제한 없이 읽습니다. 소리는 AAC, AC-3, E-AC-3, DTS, TrueHD, Opus, MP3, MP2, FLAC, Vorbis, ALAC, PCM을 읽습니다."],
    ["자막", "SRT, SMI, ASS, SSA, VTT를 읽습니다. 시간만 바꾸고 내용은 그대로 둡니다. 자막과 영상의 언어가 달라도 됩니다."],
    [
      "고칠 수 있는 자막",
      "10분 이내로 빠르거나 늦은 자막, 프레임률이 달라 점점 어긋나는 자막, 장면이 빠지거나 광고가 들어간 영상과 맞지 않는 자막을 고칩니다.",
    ],
    [
      "고치기 어려운 자막",
      "사람이 말하는 시점을 비교하므로, 대사가 적거나 10분이 안 되는 영상은 맞추지 못할 때가 많습니다. MKV 안에 잘 맞는 자막이 들어 있으면 그 자막을 기준으로 맞출 수 있습니다. 원래 자막을 지우기 전에 결과를 확인해 주세요.",
    ],
    [
      "시리즈 전체",
      ["영상과 자막을 모두 함께 넣거나 폴더를 끌어다 놓으면, 이름과 회차로 짝을 찾아 차례로 맞추고 ZIP 파일 하나로 저장할 수 있습니다. ", ["명령줄 프로그램", GITHUB], "으로도 같은 일을 할 수 있습니다."],
    ],
    [
      "파일이 가는 곳",
      "아무 데도 보내지 않습니다. 파일을 받는 서버가 없고, 다른 주소로 보내는 것을 브라우저가 막도록 설정했습니다.",
    ],
  ],
  made: "AI 모델 Claude가 만들고 사람이 방향을 정했습니다.",
  licenses: "사용한 라이브러리의 라이선스",
  credit: "예시는 Tears of Steel, (CC) Blender Foundation의 일부입니다.",
};

const query = new URLSearchParams(location.search).get("lang");
// web/ko/ is Korean for everyone. The main page follows the browser.
const page = document.documentElement.lang === "ko" ? "ko" : navigator.language;
export const texts = { en, ko };
export const language = (query ?? page).toLowerCase().startsWith("ko") ? "ko" : "en";
export const text = texts[language];

/** What to tell the user about an error of the engine. */
export function explain({ name, message }, { isShort = false } = {}) {
  const known = [
    [/no reliable match/, isShort ? text.noPlace : text.noMatch],
    [/no cues/, text.noCues],
    [/container/, text.badContainer],
    [/codec/, text.badCodec],
    [/no audio/, text.noSound],
    [/WebAssembly|CompileError|wasm/i, text.oldBrowser],
  ];
  const reason = `${name}: ${message}`;
  return known.find(([pattern]) => pattern.test(reason))?.[1] ?? text.broken(reason);
}
