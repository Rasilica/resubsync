# resubsync

[English](../README.md) | [한국어](README.ko.md) | 日本語 | [简体中文](README.zh-CN.md) | [Español](README.es.md)

動画とずれた字幕を直します。resubsync は動画の中で人が話しているタイミングを探し、字幕をその位置に合わせます。ファイル1つでも、フォルダー全体でも処理できます。

![7秒遅れた字幕が、対応するセリフの下へ移動する様子](demo.gif)

**[ブラウザーで今すぐ使う](https://rasilica.github.io/resubsync/)**（ページは英語と韓国語）。インストールは不要です。動画はお使いの端末の中だけで読み込まれ、どこにもアップロードされません。動画1本でも、シリーズ全体でも処理できます。

大量の動画をフォルダーごと処理する場合やスクリプトには、プログラムを使います。

```console
$ resubsync movie.mkv movie.srt     # movie.synced.srt に保存
$ resubsync --in-place ~/Videos     # フォルダー全体を処理し、元の字幕は .bak として残す
```

- **速い。** 2時間の映画でも1秒ほどで終わります。
- **カットされた場面にも対応。** 場面が削除されたり広告が入ったりした動画は、区間ごとに合わせます。
- **小さなプログラム1つだけ。** Python も、モデルのダウンロードも不要です。FFmpeg が必要なのは一部の形式だけです。
- **慎重。** はっきりした位置が見つからないときは字幕を変更せず、終了コードで知らせます。疑わしい区間が残った場合は、その場所を示します。
- **言語を問わない。** 話の内容ではなく、話しているタイミングを比べるためです。

最大10分までのずれと、23.976、24、25 fps の取り違えで少しずつずれていく字幕を直せます。

## 他のツールとの比較

18本の動画の字幕24個を5通りの方法でずらし、それぞれのツールで直しました。字幕10行のうち9行が元の時刻から1秒以内に収まれば成功としています。

| 120件 | resubsync 0.1.0 | ffsubsync 0.5.1 | alass 2.0.0 |
|---|---:|---:|---:|
| 成功 | **111** | 89 | 48 |
| 誤った結果 | **1** | 31 | 62 |
| 結果なし | 8 | 0 | 10 |

単純なずれやフレームレートの違いでは ffsubsync とほぼ同じです（96件中92件と89件）。差が出たのは、途中の90秒が抜けている場合です（24件中19件と0件）。動画ごとの結果と測定条件は[英語版 README](../README.md#comparison) にあります。

お手持ちの動画でも [`bench/compare.py`](../bench/compare.py) で試し、うまくいかない例を教えてください。

## インストール

お使いのシステム用のファイルをダウンロードして展開し、ターミナルで実行します。

- Mac: [Apple silicon](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-apple-darwin.tar.gz),
  [Intel](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-apple-darwin.tar.gz)
- Windows: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-pc-windows-msvc.zip)
- Linux: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-unknown-linux-musl.tar.gz),
  [ARM64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-unknown-linux-musl.tar.gz)

プログラムには署名がないため、最初はシステムに止められることがあります。Mac では展開したフォルダーで `xattr -d com.apple.quarantine resubsync` を実行してください。Windows では *詳細情報* をクリックし、*実行* を選んでください。

Rust 1.95 以降があれば、自分でビルドすることもできます。

```sh
cargo install --git https://github.com/Rasilica/resubsync
```

## 使い方

```
resubsync [オプション] 動画 字幕...
resubsync [オプション] フォルダー...

-o ファイル       NAME.synced.srt の代わりにここへ保存（字幕が1つのときのみ）
--in-place        字幕を置き換え、元のファイルを NAME.srt.bak として残す
--dry-run         保存せずに結果だけを表示
--max-offset 秒   調べるずれの上限（既定値 600）
```

プログラムのメッセージは英語です。

すでに合っている字幕があれば、別の言語のものでも、動画の代わりに指定できます。

フォルダーを指定すると、名前または話数（`S01E02`、`1x02`、`Show - 02`）が同じ動画と字幕を組み合わせます。動画が1つだけなら、その動画を使います。サブフォルダーも対象です。

終了コードは、すべての字幕が合っていれば 0、合わせられない字幕があれば 1、使い方の誤りは 2 です。

| | |
|---|---|
| 字幕 | SRT、WebVTT、ASS、SSA、SMI(SAMI、0.2.0 以降)。変更するのは時刻だけです。UTF-16 は UTF-8 で保存します。 |
| そのまま対応 | AAC、AC-3、E-AC-3、DTS、TrueHD、Opus、MP3、MP2、FLAC、Vorbis、ALAC、PCM の音声を含む MKV、WebM、MP4、MOV、AVI、TS、M2TS、MPG、VOB |
| FFmpeg があれば対応 | WMV、FLV など、FFmpeg が読める形式 |

ウェブページでは、FFmpeg が必要な形式は読めません。

## 制限

- 速度の補正はファイル全体で1つだけで、一般的なフレームレートに限ります。
- カットを見つけるには、その前後に十分なセリフが必要です。1か所のカットや広告を想定したシミュレーションでは、2,640件の92%で10行のうち9行が合いました。1〜4か所の場合は3,520件の74%でした。元のままの動画8,800件を誤って分割した例はありません。
- 結果に `check 0:13:18 to 0:27:39` のように表示されたら、その区間は別の位置のほうが合う可能性があります。カットが1か所の場合、誤った結果の70%を指摘しましたが、正しい結果の10%と、元のままの動画の5%でも表示されました。
- 動画にない場面の字幕はファイルに残りますが、1ミリ秒しか表示されません。カットの近くでは、数行が誤って隠れたり、残ったりすることがあります。
- 10分より短い動画は、判断に足りるセリフがないため、処理を断ることがよくあります。MKV の中に字幕が入っていれば、どの言語でも手がかりになります。3分の動画34件の試験では、中の字幕がない場合は11件、ある場合は24件を直せました。
- まれに、別の動画の字幕を正しいと判断することがあります。音声が8分以上ある動画で、別の動画の字幕を11,837回試したところ、1回受け入れました。
- 使用する音声トラックは1つだけです。既定のトラックを優先し、読めない場合は読める最初のトラックを使います。

仕組みは[英語版 README](../README.md#how-it-works) で説明しています。話しているタイミングを FFT で比べるという発想は [ffsubsync](https://github.com/smacke/ffsubsync) によるものです。

## AI による制作

コード、テスト、README、この翻訳は、Anthropic の AI モデル Claude が書きました。方向性を決め、公開を承認したのは人間です。上記の数値は推定ではなく、測定した値です。

## ライセンス

[MIT](../LICENSE)。音声デコーダーの [Symphonia](https://github.com/pdeljanov/Symphonia) と [symphonia-opus](https://github.com/jiztastamablastamarang/symphonia-opus) は MPL-2.0 です。デモには *Tears of Steel* を使用しています。(CC) Blender Foundation、mango.blender.org、CC BY 3.0。
