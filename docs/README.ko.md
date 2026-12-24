# resubsync

[English](../README.md) | 한국어 | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md)

영상과 어긋난 자막을 맞춰 줍니다. resubsync는 영상에서 사람이 말하는 시점을 찾아 자막을 그 위치로 옮깁니다. 파일 하나도, 폴더 전체도 한 번에 처리합니다.

![7초 늦은 자막이 해당하는 대사 아래로 이동하는 모습](demo.gif)

**[브라우저에서 바로 사용하기](https://rasilica.github.io/resubsync/ko/)**: 설치할 것이 없습니다. 영상은 사용하는 기기 안에서만 읽고 어디에도 올리지 않습니다. 영상 한 편도, 시리즈 전체도 넣을 수 있습니다.

많은 영상을 폴더째 처리하거나 스크립트에서 쓰려면 프로그램을 사용합니다.

```console
$ resubsync movie.mkv movie.srt     # movie.synced.srt로 저장
$ resubsync --in-place ~/Videos     # 폴더 전체를 처리하고 원본은 .bak으로 보관
```

- **빠릅니다.** 2시간짜리 영화도 1초 정도면 끝납니다.
- **잘린 장면도 맞춥니다.** 장면이 삭제되거나 중간에 광고가 들어간 영상은 구간마다 따로 맞춥니다.
- **작은 프로그램 하나면 됩니다.** Python도, 따로 내려받을 AI 모델도 필요 없습니다. FFmpeg는 일부 형식에만 필요합니다.
- **신중합니다.** 확실한 위치를 찾지 못하면 자막을 바꾸지 않고 종료 코드로 알립니다. 의심스러운 구간이 남으면 어디인지 알려 줍니다.
- **언어를 가리지 않습니다.** 말의 내용이 아니라 말하는 시점을 비교하기 때문입니다.

최대 10분까지 밀린 자막과, 23.976, 24, 25fps가 서로 뒤바뀌어 점점 어긋나는 자막을 고칩니다.

## 다른 도구와 비교

영상 18편의 자막 24개를 다섯 가지 방식으로 어긋나게 한 뒤 고치게 했습니다. 자막 열 줄 중 아홉 줄이 원래 시각과 1초 이내로 맞으면 성공으로 보았습니다.

| 120건 | resubsync 0.1.0 | ffsubsync 0.5.1 | alass 2.0.0 |
|---|---:|---:|---:|
| 성공 | **111** | 89 | 48 |
| 틀린 결과 | **1** | 31 | 62 |
| 결과 없음 | 8 | 0 | 10 |

단순히 밀렸거나 프레임률이 다른 자막은 ffsubsync와 비슷합니다(96건 중 92건과 89건). 차이는 중간에 90초가 빠진 경우에서 났습니다(24건 중 19건과 0건). 영상별 결과와 측정 조건은 [영어 README](../README.md#comparison)에 있습니다.

가지고 계신 영상에서도 [`bench/compare.py`](../bench/compare.py)로 시험해 보고, 맞지 않는 경우를 알려 주세요.

## 설치

사용하는 시스템에 맞는 파일을 내려받아 압축을 풀고 터미널에서 실행합니다.

- Mac: [Apple silicon](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-apple-darwin.tar.gz),
  [Intel](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-apple-darwin.tar.gz)
- Windows: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-pc-windows-msvc.zip)
- Linux: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-unknown-linux-musl.tar.gz),
  [ARM64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-unknown-linux-musl.tar.gz)

프로그램에 서명이 없어서 처음에는 시스템이 실행을 막을 수 있습니다. Mac에서는 압축을 푼 폴더에서 `xattr -d com.apple.quarantine resubsync`를 실행하세요. Windows에서는 *추가 정보*를 누른 다음 *실행*을 선택하세요.

Rust 1.95 이상이 있다면 직접 빌드할 수도 있습니다.

```sh
cargo install --git https://github.com/Rasilica/resubsync
```

## 사용법

```
resubsync [옵션] 영상 자막...
resubsync [옵션] 폴더...

-o 파일           NAME.synced.srt 대신 이 파일에 저장 (자막이 하나일 때만)
--in-place        자막을 바꾸고 원본은 NAME.srt.bak으로 보관
--dry-run         저장하지 않고 결과만 표시
--max-offset 초   찾아볼 최대 이동량 (기본값 600)
```

프로그램이 표시하는 메시지는 영어입니다.

이미 잘 맞는 자막이 있다면, 다른 언어의 자막이라도 영상 자리에 대신 넣을 수 있습니다.

폴더를 지정하면 이름이나 회차 번호(`S01E02`, `1x02`, `2화`)가 같은 영상과 자막을 짝지어 줍니다. 영상이 하나뿐이면 그 영상을 사용합니다. 하위 폴더도 함께 처리합니다.

종료 코드는 모든 자막이 맞으면 0, 맞추지 못한 자막이 있으면 1, 사용법이 잘못되었으면 2입니다.

| | |
|---|---|
| 자막 | SRT, WebVTT, ASS, SSA, SMI(SAMI, 0.2.0부터). 시각만 바꿉니다. UTF-16 자막은 UTF-8로 저장합니다. |
| 바로 지원 | AAC, AC-3, E-AC-3, DTS, TrueHD, Opus, MP3, MP2, FLAC, Vorbis, ALAC, PCM 음성이 든 MKV, WebM, MP4, MOV, AVI, TS, M2TS, MPG, VOB |
| FFmpeg가 있으면 지원 | WMV, FLV 등 FFmpeg가 읽는 형식 |

웹 페이지에서는 FFmpeg가 필요한 형식을 읽지 못합니다.

## 한계

- 파일 전체에 재생 속도 하나만 적용하며, 흔히 쓰이는 프레임률만 다룹니다.
- 잘린 장면은 그 앞뒤에 대사가 충분해야 찾을 수 있습니다. 한 곳이 잘리거나 광고가 들어간 상황을 모의로 시험했을 때 2,640건 중 92%에서 자막 열 줄 중 아홉 줄이 맞았습니다. 한 곳에서 네 곳까지 잘린 경우에는 3,520건 중 74%였습니다. 온전한 영상 8,800건은 하나도 잘못 나누지 않았습니다.
- 결과에 `check 0:13:18 to 0:27:39`처럼 나오면 그 구간은 다른 위치가 더 맞을 수 있다는 뜻입니다. 한 곳이 잘린 경우에 틀린 결과의 70%를 짚어 냈지만, 맞는 결과의 10%와 온전한 영상의 5%에도 나왔습니다.
- 영상에 없는 장면의 자막은 파일에 남지만 1밀리초만 표시됩니다. 잘린 지점 근처의 자막 몇 줄은 잘못 숨겨지거나 남아 있을 수 있습니다.
- 10분보다 짧은 영상은 확신할 만큼 대사가 많지 않아 거부하는 경우가 많습니다. MKV 안에 자막이 들어 있으면 언어와 관계없이 도움이 됩니다. 3분짜리 영상 34건을 시험했을 때, 안에 든 자막이 없으면 11건, 있으면 24건을 고쳤습니다.
- 드물지만 엉뚱한 자막을 맞다고 판단할 수도 있습니다. 음성이 8분 이상인 영상에 다른 영상의 자막을 11,837번 넣었을 때 한 번 받아들였습니다.
- 음성 트랙은 하나만 사용합니다. 기본 트랙을 먼저 쓰고, 읽을 수 없으면 읽을 수 있는 첫 트랙을 씁니다.

동작 원리는 [영어 README](../README.md#how-it-works)에 있습니다. 말하는 시점을 FFT로 비교하는 아이디어는 [ffsubsync](https://github.com/smacke/ffsubsync)에서 가져왔습니다.

## AI로 제작

Anthropic의 AI 모델인 Claude가 코드와 테스트, README와 이 번역을 작성했습니다. 방향을 정하고 공개를 승인한 것은 사람입니다. 위의 수치는 추정이 아니라 측정한 값입니다.

## 라이선스

[MIT](../LICENSE). 음성 디코더인 [Symphonia](https://github.com/pdeljanov/Symphonia)와 [symphonia-opus](https://github.com/jiztastamablastamarang/symphonia-opus)는 MPL-2.0을 따릅니다. 시연 영상은 *Tears of Steel*로 만들었습니다. (CC) Blender Foundation, mango.blender.org, CC BY 3.0.
