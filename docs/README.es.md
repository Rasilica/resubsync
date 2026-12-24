# resubsync

[English](../README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | Español

Corrige subtítulos desincronizados. resubsync detecta cuándo habla alguien en el vídeo y mueve los subtítulos para que coincidan, en un solo archivo o en una carpeta entera.

![Unos subtítulos con siete segundos de retraso se colocan bajo el diálogo que les corresponde](demo.gif)

**[Úsalo en el navegador](https://rasilica.github.io/resubsync/)** (en inglés o coreano), sin instalar nada. La página lee los vídeos en tu propio dispositivo y no sube nada. Admite un solo vídeo o una serie entera.

O como programa, para colecciones enteras y scripts:

```console
$ resubsync movie.mkv movie.srt     # guarda movie.synced.srt
$ resubsync --in-place ~/Videos     # una carpeta entera; los originales quedan como .bak
```

- **Rápido.** Tarda alrededor de un segundo en una película de dos horas.
- **Tiene en cuenta los cortes.** Si falta una escena o se añadió publicidad, ajusta cada parte por separado.
- **Un solo programa pequeño.** Sin Python y sin modelos que descargar. FFmpeg solo hace falta para algunos formatos.
- **Prudente.** Si ninguna posición destaca con claridad, no cambia el subtítulo y lo indica con el código de salida. Si quedan partes dudosas, dice cuáles son.
- **Cualquier idioma.** Compara cuándo se habla, no lo que se dice.

Corrige desfases de hasta 10 minutos y las confusiones habituales entre 23,976, 24 y 25 fps.

## Comparación

Se desajustaron de cinco maneras 24 subtítulos de 18 vídeos y se repararon con cada herramienta. Una reparación es correcta si nueve de cada diez líneas quedan a menos de un segundo de su tiempo original.

| 120 reparaciones | resubsync 0.1.0 | ffsubsync 0.5.1 | alass 2.0.0 |
|---|---:|---:|---:|
| correctas | **111** | 89 | 48 |
| resultado erróneo | **1** | 31 | 62 |
| sin resultado | 8 | 0 | 10 |

Con desfases simples y errores de fps está más o menos a la par de ffsubsync (92 y 89 de 96). La diferencia aparece cuando faltan 90 segundos en medio (19 y 0 de 24). Los resultados de cada vídeo y las condiciones están en el [README en inglés](../README.md#comparison).

Prueba tus propios vídeos con [`bench/compare.py`](../bench/compare.py) y cuéntanos qué falla.

## Instalación

Descarga el archivo para tu sistema, descomprímelo y ejecútalo en una terminal:

- Mac: [Apple silicon](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-apple-darwin.tar.gz),
  [Intel](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-apple-darwin.tar.gz)
- Windows: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-pc-windows-msvc.zip)
- Linux: [x86-64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-x86_64-unknown-linux-musl.tar.gz),
  [ARM64](https://github.com/Rasilica/resubsync/releases/latest/download/resubsync-aarch64-unknown-linux-musl.tar.gz)

Los programas no están firmados, así que el sistema puede bloquearlos al principio. En Mac, ejecuta `xattr -d com.apple.quarantine resubsync` en la carpeta descomprimida. En Windows, elige *Más información* y *Ejecutar de todas formas*.

También puedes compilarlo con Rust 1.95 o posterior:

```sh
cargo install --git https://github.com/Rasilica/resubsync
```

## Uso

```
resubsync [opciones] VÍDEO SUBTÍTULO...
resubsync [opciones] CARPETA...

-o ARCHIVO        guarda aquí en lugar de NAME.synced.srt (un solo subtítulo)
--in-place        reemplaza el subtítulo y conserva el original como NAME.srt.bak
--dry-run         muestra el resultado sin guardar nada
--max-offset SEG  desfase máximo que se busca (600 por defecto)
```

El programa muestra sus mensajes en inglés.

Un subtítulo que ya esté sincronizado, en cualquier idioma, puede ocupar el lugar del vídeo.

En una carpeta, cada subtítulo se empareja con el vídeo del mismo nombre o número de episodio (`S01E02`, `1x02`, `Show - 02`), o con el único vídeo que haya. Se incluyen las subcarpetas.

El código de salida es 0 si todos los subtítulos están sincronizados, 1 si alguno quedó sin ajustar y 2 si el uso es incorrecto.

| | |
|---|---|
| Subtítulos | SRT, WebVTT, ASS, SSA y SMI (SAMI, desde la 0.2.0). Solo cambian los tiempos. UTF-16 se guarda como UTF-8. |
| Sin instalar nada más | MKV, WebM, MP4, MOV, AVI, TS, M2TS, MPG y VOB con AAC, AC-3, E-AC-3, DTS, TrueHD, Opus, MP3, MP2, FLAC, Vorbis, ALAC o PCM |
| Con FFmpeg instalado | WMV, FLV y cualquier otro formato que lea FFmpeg |

La página web no lee los formatos que necesitan FFmpeg.

## Límites

- Una sola corrección de velocidad para todo el archivo, y solo entre los fps habituales.
- Para encontrar un corte hace falta suficiente diálogo antes y después. En simulaciones con un corte o una pausa publicitaria, nueve de cada diez líneas quedaron bien en el 92 % de 2.640 casos. Con entre uno y cuatro cortes fue el 74 % de 3.520. Ninguno de los 8.800 vídeos intactos se dividió por error.
- Si el resultado incluye `check 0:13:18 to 0:27:39`, esa parte del vídeo quizá encaje mejor en otra posición. Con un solo corte, el aviso señaló el 70 % de las reparaciones erróneas, pero también apareció en el 10 % de las correctas y en el 5 % de los vídeos intactos.
- Las líneas de una escena que no está en el vídeo se conservan en el archivo, pero solo se muestran durante un milisegundo. Cerca del corte, algunas líneas pueden ocultarse por error o seguir visibles.
- Los vídeos de menos de unos 10 minutos se rechazan a menudo, porque hay muy poco diálogo para estar seguro. Un subtítulo dentro de un MKV ayuda, en cualquier idioma: con él se repararon 24 de 34 vídeos de 3 minutos, en lugar de 11.
- Una coincidencia errónea es improbable, pero posible. De 11.837 pruebas con subtítulos de otros vídeos y al menos 8 minutos de audio, se aceptó una.
- Solo se usa una pista de audio: la predeterminada o, si no se puede leer, la primera que sí.

El funcionamiento se explica en el [README en inglés](../README.md#how-it-works). La idea de comparar los momentos de habla con una FFT procede de [ffsubsync](https://github.com/smacke/ffsubsync).

## Hecho con IA

Claude, un modelo de IA de Anthropic, escribió el código, las pruebas, el README y esta traducción. Una persona decidió el rumbo y aprobó lo que se publicó. Las cifras anteriores se midieron, no son estimaciones.

## Licencia

[MIT](../LICENSE). Los decodificadores de audio de [Symphonia](https://github.com/pdeljanov/Symphonia) y [symphonia-opus](https://github.com/jiztastamablastamarang/symphonia-opus) usan la licencia MPL-2.0. La demostración utiliza *Tears of Steel*, (CC) Blender Foundation, mango.blender.org, CC BY 3.0.
