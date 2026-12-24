# resubsync

[English](../README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | 简体中文 | [Español](README.es.md)

修复与视频不同步的字幕。resubsync 会找出视频中有人说话的时刻，并把字幕移动到对应的位置。既可以处理单个文件，也可以处理整个文件夹。

![晚了 7 秒的字幕移动到对应的台词下方](demo.gif)

**[直接在浏览器中使用](https://rasilica.github.io/resubsync/)**（页面为英语和韩语），无需安装。视频只在您自己的设备上读取，不会上传到任何地方。可以处理一个视频，也可以处理整部剧集。

如需处理大量文件夹或在脚本中使用，请使用程序：

```console
$ resubsync movie.mkv movie.srt     # 保存为 movie.synced.srt
$ resubsync --in-place ~/Videos     # 处理整个文件夹，原字幕保留为 .bak
```

- **速度快。** 两小时的电影大约只需一秒。
- **能处理剪辑过的视频。** 如果有场景被剪掉或插入了广告，每一段会分别对齐。
- **只有一个小程序。** 不需要 Python，也不需要下载模型。只有少数格式需要 FFmpeg。
- **谨慎。** 找不到明确的位置时，不会改动字幕，并通过退出码告知。如果仍有可疑的部分，会指出在哪里。
- **不限语言。** 它比较的是说话的时刻，而不是说话的内容。

可以修复最多 10 分钟的偏移，以及因混淆 23.976、24 和 25 fps 而逐渐错位的字幕。

## 与其他工具比较

我们用五种方式打乱了 18 个视频的 24 个字幕，再让各个工具修复。如果十行字幕中有九行与原时间相差不到一秒，就算成功。

| 120 次 | resubsync 0.1.0 | ffsubsync 0.5.1 | alass 2.0.0 |
|---|---:|---:|---:|
| 成功 | **111** | 89 | 48 |
| 结果错误 | **1** | 31 | 62 |
| 没有结果 | 8 | 0 | 10 |

对于单纯的偏移和帧率错误，它与 ffsubsync 差不多（96 次中分别成功 92 次和 89 次）。差别在于中间缺少 90 秒的情况（24 次中分别成功 19 次和 0 次）。每个视频的结果和测试条件见[英文 README](../README.md#comparison)。

欢迎用 [`bench/compare.py`](../bench/compare.py) 测试您自己的视频，并告诉我们哪些情况会失败。

## 安装

下载适合您系统的文件，解压后在终端中运行：

- Mac: [Apple silicon](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-apple-darwin.tar.gz),
  [Intel](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-apple-darwin.tar.gz)
- Windows: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-pc-windows-msvc.zip)
- Linux: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-unknown-linux-musl.tar.gz),
  [ARM64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-unknown-linux-musl.tar.gz)

程序没有签名，所以系统一开始可能会阻止运行。在 Mac 上，请在解压后的文件夹中运行 `xattr -d com.apple.quarantine resubsync`。在 Windows 上，请点击*更多信息*，再选择*仍要运行*。

如果您有 Rust 1.95 或更高版本，也可以自行编译：

```sh
cargo install --git https://github.com/Rasilica/resubsync
```

## 用法

```
resubsync [选项] 视频 字幕...
resubsync [选项] 文件夹...

-o 文件           保存到此文件，而不是 NAME.synced.srt（仅限一个字幕）
--in-place        替换字幕，并把原文件保留为 NAME.srt.bak
--dry-run         只显示结果，不保存
--max-offset 秒   查找的最大偏移（默认 600）
```

程序显示的信息为英文。

如果已有同步的字幕，即使是其他语言的，也可以用它代替视频。

指定文件夹时，程序会把名称或集数（`S01E02`、`1x02`、`Show - 02`）相同的视频和字幕配对。如果只有一个视频，就使用该视频。子文件夹也会一并处理。

退出码：所有字幕都已同步为 0，有字幕未能处理为 1，用法错误为 2。

| | |
|---|---|
| 字幕 | SRT、WebVTT、ASS、SSA、SMI(SAMI,0.2.0 起)。只修改时间。UTF-16 会保存为 UTF-8。 |
| 直接支持 | 包含 AAC、AC-3、E-AC-3、DTS、TrueHD、Opus、MP3、MP2、FLAC、Vorbis、ALAC 或 PCM 音频的 MKV、WebM、MP4、MOV、AVI、TS、M2TS、MPG 和 VOB |
| 安装 FFmpeg 后支持 | WMV、FLV，以及 FFmpeg 能读取的其他格式 |

网页无法读取需要 FFmpeg 的格式。

## 局限

- 整个文件只使用一种速度校正，并且仅限常见的帧率。
- 只有剪辑处前后都有足够的对话时，才能找到剪辑位置。在模拟一处剪辑或广告的 2,640 次测试中，92% 的情况下十行字幕有九行正确。有一到四处时，3,520 次中为 74%。8,800 个完整的视频都没有被错误地分段。
- 如果结果中出现 `check 0:13:18 to 0:27:39`，表示这一段可能更适合其他位置。在只有一处剪辑的测试中，它指出了 70% 的错误结果，但也出现在 10% 的正确结果和 5% 的完整视频中。
- 视频中不存在的场景，其字幕会保留在文件中，但只显示一毫秒。剪辑处附近可能有几行被误隐藏或仍然显示。
- 短于约 10 分钟的视频常常会被拒绝，因为对话太少，无法确定。如果 MKV 中包含字幕，无论哪种语言都会有帮助：在 34 个 3 分钟的视频中，没有内置字幕时修复了 11 个，有内置字幕时修复了 24 个。
- 错误匹配很少见，但有可能发生。在音频不少于 8 分钟的视频上，用其他视频的字幕测试了 11,837 次，有一次被接受。
- 只使用一条音轨：优先使用默认音轨，如果无法读取，则使用第一条可以读取的音轨。

工作原理见[英文 README](../README.md#how-it-works)。用 FFT 比较说话时刻的想法来自 [ffsubsync](https://github.com/smacke/ffsubsync)。

## 由 AI 制作

代码、测试、README 和本翻译均由 Anthropic 的 AI 模型 Claude 编写。方向由人决定，发布也经过人的批准。以上数字均为实测，而非估计。

## 许可证

[MIT](../LICENSE)。音频解码器 [Symphonia](https://github.com/pdeljanov/Symphonia) 和 [symphonia-opus](https://github.com/jiztastamablastamarang/symphonia-opus) 采用 MPL-2.0。演示使用了 *Tears of Steel*，(CC) Blender Foundation，mango.blender.org，CC BY 3.0。
