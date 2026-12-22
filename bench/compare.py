"""Knock in-sync subtitles out of sync, repair them with each tool and measure what is left.

usage: python3 bench/compare.py VIDEO SUBTITLE [VIDEO SUBTITLE ...]

Error is the distance from the published time that nine in ten repaired cues stay within. Tools
are found through RESUBSYNC, FFSUBSYNC and ALASS, or on PATH. Missing tools are left out.
"""

import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

STAMP = re.compile(r"(\d+):(\d\d):(\d\d)[,.](\d{3})")
# What each kind of damage does to a cue at `t` seconds in subtitles that end at `n`.
DAMAGE = {
    "+7.3 s": lambda t, n: t + 7.3,
    "-41 s": lambda t, n: t - 41,
    "25 fps": lambda t, n: t * 23.976 / 25,
    "24 fps +3 s": lambda t, n: t * 23.976 / 24 + 3,
    # As if made for a version without 90 seconds in the middle. Its cues are dropped.
    "scene missing": lambda t, n: t if t < n / 2 else None if t < n / 2 + 90 else t - 90,
}
RUNS = 3
# Uses the audio even when the video holds subtitles. FFSUBSYNC_OPTIONS adds more, such as
# --split-penalty.
FFSUBSYNC_OPTIONS = ["--reference-stream", "a:0", *os.environ.get("FFSUBSYNC_OPTIONS", "").split()]
TOOLS = {
    "resubsync": lambda exe, v, s, o: [exe, v, s, "-o", o],
    "ffsubsync": lambda exe, v, s, o: [exe, v, "-i", s, "-o", o, *FFSUBSYNC_OPTIONS],
    "alass": lambda exe, v, s, o: [exe, v, s, o],
}


def seconds(match):
    hours, minutes, secs, ms = map(int, match.groups())
    return hours * 3600 + minutes * 60 + secs + ms / 1000


def stamp(value):
    ms = max(0, round(value * 1000))
    return f"{ms // 3600000:02}:{ms // 60000 % 60:02}:{ms // 1000 % 60:02},{ms % 1000:03}"


def blocks(text):
    return re.split(r"\n\s*\n", text.replace("\r", ""))


def starts(text):
    """Start time per cue text, so that dropped or merged cues do not shift the comparison."""
    found = {}
    for block in blocks(text):
        lines = block.strip().split("\n")
        at = next((i for i, line in enumerate(lines) if "-->" in line), None)
        if at is not None and (match := STAMP.search(lines[at])):
            found.setdefault(" ".join(lines[at + 1 :]), []).append(seconds(match))
    return {key: times[0] for key, times in found.items() if len(times) == 1}


def damaged(text, damage, end):
    kept = []
    for block in blocks(text):
        first = STAMP.search(block)
        moved = damage(seconds(first), end) if first else 0
        if moved is None:
            continue
        shift = lambda m: stamp(moved + (seconds(m) - seconds(first)))
        kept.append(STAMP.sub(shift, block))
    return "\n\n".join(kept)


def main():
    pairs = list(zip(sys.argv[1::2], sys.argv[2::2]))
    if not pairs:
        sys.exit(__doc__)
    tools = {n: os.environ.get(n.upper()) or shutil.which(n) for n in TOOLS}
    tools = {n: exe for n, exe in tools.items() if exe}
    print("| film | damage |" + "".join(f" {n} error | {n} time |" for n in tools))
    print("|---|---|" + "---:|---:|" * len(tools))
    for video, subtitle in pairs:
        text = Path(subtitle).read_text(encoding="utf-8-sig", errors="replace")
        truth = starts(text)
        end = max(truth.values())
        for name, damage in DAMAGE.items():
            row = f"| {Path(video).name}, {Path(subtitle).name} | {name} |"
            with tempfile.TemporaryDirectory() as folder:
                broken, fixed = Path(folder, "in.srt"), Path(folder, "out.srt")
                broken.write_text(damaged(text, damage, end), encoding="utf-8")
                # Cues that the damage pushed before zero cannot be judged.
                judged = [k for k, t in truth.items() if (damage(t, end) or 0) > 0]
                for tool, exe in tools.items():
                    best = float("inf")
                    for _ in range(RUNS):
                        fixed.unlink(missing_ok=True)
                        began = time.perf_counter()
                        command = TOOLS[tool](exe, video, str(broken), str(fixed))
                        subprocess.run(command, capture_output=True)
                        best = min(best, time.perf_counter() - began)
                    if not fixed.exists():
                        row += f" failed | {best:.2f} s |"
                        continue
                    result = starts(fixed.read_text(encoding="utf-8-sig", errors="replace"))
                    errors = [abs(result[k] - truth[k]) for k in judged if k in result]
                    row += f" {statistics.quantiles(errors, n=10)[8]:.2f} s | {best:.2f} s |"
            print(row, flush=True)


if __name__ == "__main__":
    main()
