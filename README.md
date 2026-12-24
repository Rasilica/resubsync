# resubsync

English | [한국어](docs/README.ko.md) | [日本語](docs/README.ja.md) | [简体中文](docs/README.zh-CN.md) | [Español](docs/README.es.md)

Fix out-of-sync subtitles. resubsync listens for speech in the video and moves the subtitles to
match it, for one file or a whole library.

![Subtitles that are seven seconds late slide under the speech they belong to](docs/demo.gif)

**[Try it in your browser](https://rasilica.github.io/resubsync/)**, with nothing to install. The page reads
the videos on your own device and uploads nothing. It takes one video or a whole series.

Or as a program, for whole libraries and scripts:

```console
$ resubsync movie.mkv movie.srt     # writes movie.synced.srt
$ resubsync --in-place ~/Videos     # a whole library, keeping the originals as .bak
```

- **Fast.** About a second for a two-hour film.
- **Follows cuts.** When a scene was cut or an ad break added, each part gets its own shift.
- **One small program.** No Python and no model to download. FFmpeg is only needed for a few
  formats.
- **Careful.** When no position clearly stands out, the subtitle is left unchanged and the exit
  code says so. Parts that remain doubtful are pointed out.
- **Any language.** It compares when people speak, not what they say.

It corrects shifts of up to 10 minutes and the usual frame rate mix-ups between 23.976, 24 and
25 fps.

## Comparison

Published subtitles were damaged in five ways and then repaired: 7.3 s late, 41 s early, timed for
25 fps, timed for 24 fps and 3 s late, and made for a version without 90 seconds in the middle. A
repair counts when nine in ten lines are within a second of their published time.

| Film | resubsync 0.1.0 | | ffsubsync 0.5.1 | | alass 2.0.0 | |
|---|---:|---:|---:|---:|---:|---:|
| | repaired | time | repaired | time | repaired | time |
| McLintock! (127 min, AC-3) | **5 of 5** | 0.8 to 1.6 s | 4 of 5 | 9 s | 4 of 5 | 5 s |
| Charade (113 min, AC-3) | **5 of 5** | 0.4 to 1.3 s | 4 of 5 | 9 s | 4 of 5 | 4 s |
| Night of the Living Dead (96 min, AC-3) | **5 of 5** | 0.7 to 0.9 s | 4 of 5 | 6 s | rejected ¹ | |
| The Battle of Britain (53 min, AAC) | **5 of 5** | 0.3 to 0.5 s | 2 of 5 | 4 s | 0 of 5 | 2 s |
| Tears of Steel (12 min, MP3) | 4 of 5 ² | 0.1 to 0.2 s | 4 of 5 | 1 s | 0 of 5 | 1 s |
| Sintel (15 min, AC-3 5.1) | **4 of 5** ² | 0.5 s | 0 of 5 ³ | 2 s | 0 of 5 | 1 s |

¹ alass does not accept a malformed line in this file.\
² The missing scene was too much for these short films. resubsync left the subtitle unchanged,
while the other tools wrote a wrong result.\
³ ffsubsync was told to use the audio. By default it would use the subtitles inside this file.

Apple M4 Pro, files already in the disk cache, best of three runs, default settings otherwise. When
the other tools find the right position they are often slightly more precise: resubsync stayed
within 0.03 to 0.21 s for the four long films and 0.84 s at worst, ffsubsync within 0.18 s.
`ffsubsync --split-penalty`, which is meant for missing scenes, did not repair them here either.

The same was done once with 18 subtitles of 12 more videos from Wikimedia Commons: a variety show,
travel, news, short films, animation and older films in Korean, Japanese and English.

| 90 repairs | resubsync 0.1.0 | ffsubsync 0.5.1 | alass 2.0.0 |
|---|---:|---:|---:|
| repaired | **83** | 71 | 40 |
| wrong result | **1** ⁴ | 19 | 45 |
| no result | 6 ⁵ | 0 | 5 |
| median time | **0.5 s** | 3.7 s | 2.3 s |

⁴ In the variety show, where people hardly ever stop talking, the missing scene was placed four
minutes early. resubsync told which part to check.\
⁵ All five for a Japanese animation, of which ffsubsync repaired four, and one for a news clip.

Please try your own videos with [`bench/compare.py`](bench/compare.py) and report what fails.

## Install

Download the program for your system, unpack it and run it in a terminal:

- Mac: [Apple silicon](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-apple-darwin.tar.gz),
  [Intel](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-apple-darwin.tar.gz)
- Windows: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-pc-windows-msvc.zip)
- Linux: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-unknown-linux-musl.tar.gz),
  [ARM64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-unknown-linux-musl.tar.gz)

The programs are not signed, so the system may stop them at first. On a Mac, run
`xattr -d com.apple.quarantine resubsync` in the unpacked folder. On Windows, choose *More info* and
*Run anyway*.

Or build it with Rust 1.95 or newer:

```sh
cargo install --git https://github.com/Rasilica/resubsync
```

## Use

```
resubsync [options] VIDEO SUBTITLE...
resubsync [options] FOLDER...

-o FILE           write here instead of NAME.synced.srt (one subtitle only)
--in-place        replace the subtitle and keep the original as NAME.srt.bak
--dry-run         report without writing
--max-offset SEC  largest shift to consider (default 600)
```

A subtitle that is already in sync, in any language, can take the place of `VIDEO`.

In a folder, subtitles are matched to videos with the same name or episode number (`S01E02`,
`1x02`, `Show - 02`), or to the only video there. Subfolders are included.

The exit code is 0 when every subtitle is in sync, 1 when any was left out and 2 for wrong usage.

| | |
|---|---|
| Subtitles | SRT, WebVTT, ASS, SSA, SMI (SAMI, since 0.2.0). Only the times change. UTF-16 is written as UTF-8. |
| Built in | MKV, WebM, MP4, MOV, AVI, TS, M2TS, MPG and VOB with AAC, AC-3, E-AC-3, DTS, TrueHD, Opus, MP3, MP2, FLAC, Vorbis, ALAC or PCM |
| With FFmpeg installed | WMV, FLV and whatever else it reads |

The web page reads only the built-in formats.

## Limits

- One speed for the whole file, and one of the usual frame rates.
- A cut is found when enough people speak on both sides of it. In simulations with one cut or ad
  break at a random place, nine in ten lines were right in 92% of 2,640 films and episodes: 96% for
  six older films and 88% for eleven mostly shorter videos. The rest mostly had the break within a
  few minutes of the beginning or end. With one to four breaks it was 74% of 3,520. None of 8,800
  intact ones were split.
- `check 0:13:18 to 0:27:39` in the report means that this part of the video may fit better
  elsewhere. With one cut this pointed at 70% of the wrong repairs, but also came up for 10% of the
  right ones and 5% of the intact videos.
- Lines from a scene that the video lacks stay in the file but are shown for only a millisecond. A
  few lines next to the cut may be hidden by mistake or stay visible.
- Clips under about ten minutes are often refused, as there is too little speech to be sure. In
  tests half of the 5-minute clips and most of the 3-minute clips were. A subtitle inside an MKV
  helps, in any language: with one, 24 of 34 clips of 3 minutes were repaired instead of 11.
- A wrong match is unlikely but possible. Of 11,837 subtitles of other videos, tried with at least
  8 minutes of audio, one was accepted.
- Only one audio track is used: the default one, or else the first that can be read.

## How it works

1. Read a sixth of the audio in 20-second pieces spread over the film, on every core.
2. Score every 16 ms for speech with a small neural voice detector,
   [earshot](https://crates.io/crates/earshot).
3. Compare the scores with the times subtitles are on screen, for every shift and frame rate at
   once, by FFT cross-correlation.
4. Stop when one position stands out. Otherwise try the times of a subtitle inside the video, if
   there is one and the voices do not contradict it, and read the next sixth.
5. If a part of the film seems to fit better elsewhere, read all of it and find the best sequence of
   shifts, where every change has to earn its place.

The idea of matching speech activity with an FFT comes from
[ffsubsync](https://github.com/smacke/ffsubsync), which has more options and is well worth a look.

## The web page

[`web`](web) holds the page. It runs the same code as the program, compiled to WebAssembly, and its
security policy keeps the browser from sending anything to another server. To run it yourself:

```sh
rustup target add wasm32-unknown-unknown
sh web/build.sh
python3 -m http.server --directory web
```

## Made with AI

Claude, an AI model by Anthropic, wrote the code, the tests and this README. A person chose the
direction and approved what was published. The numbers above were measured, not estimated.

## License

[MIT](LICENSE). The audio decoders of [Symphonia](https://github.com/pdeljanov/Symphonia) and
[symphonia-opus](https://github.com/jiztastamablastamarang/symphonia-opus) are under MPL-2.0. The demo and the test clip in `tests/data` are from *Tears of Steel*, (CC) Blender
Foundation, mango.blender.org, under CC BY 3.0.
