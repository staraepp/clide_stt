<p align="center">
  <img src="assets/icon.svg" width="104" alt="Clide icon">
</p>

<h1 align="center">Clide</h1>

<p align="center">
  <b>System-wide dictation that never leaves your machine.</b><br>
  Hold one shortcut, speak, and the text lands in whatever app you were typing in.
</p>

<p align="center">
  <a href="https://github.com/staraepp/clide_stt/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/staraepp/clide_stt?style=flat-square&color=111111"></a>
  <img alt="macOS 13+ and Windows x64" src="https://img.shields.io/badge/platform-macOS%2013%2B%20%7C%20Windows%20x64-111111?style=flat-square">
  <img alt="100% on-device" src="https://img.shields.io/badge/transcription-100%25%20on--device-111111?style=flat-square">
</p>

Clide is a local-first dictation app for macOS and Windows. Apple Speech, Whisper
and Parakeet run on your hardware. There is no account, no cloud API key, and no
audio leaving the device.

```text
shortcut → capture → transcribe → process → insert → history
```

## Install

**[Download the latest release](https://github.com/staraepp/clide_stt/releases/latest)**

- **macOS** — the `.dmg` (Apple Silicon). Developer ID signed, Apple-notarized and
  stapled; drag it into Applications.
- **Windows** — the CUDA `setup.exe`. Unsigned, so SmartScreen may warn. WebView2
  is required; CUDA acceleration needs an NVIDIA driver 580 or newer and falls
  back to CPU otherwise.

On first launch, Clide walks through microphone access, Accessibility access,
your shortcut and an engine, then asks you to run one real dictation before
opening the dashboard.

## Why Clide?

| | Cloud dictation | Clide |
| --- | --- | --- |
| Where audio goes | A vendor's servers | Stays on this machine |
| Account or API key | Usually required | None |
| Offline | No | Yes, once a model is downloaded |
| Your history | A vendor database | A local SQLite file you can open |
| Cost | Usually a subscription | No subscription |

- **It lands in the app you were using.** Accessibility insertion on macOS,
  native input on Windows, and the clipboard no matter what.
- **It learns how you spell.** The dictionary records the words you actually
  dictate and respells the ones you add by hand.
- **It is fast where it matters.** Models are warmed on launch; Apple Speech can
  type live as you talk; Whisper runs on Metal or CUDA.
- **It is yours to script.** An optional local HTTP API exposes health, models,
  transcription and an event stream.

## Features

- **One smart shortcut.** Hold-to-talk or press-to-toggle, configured once and
  used everywhere.
- **A tiny HUD.** A small waveform that never steals focus.
- **On-device engines.** Apple Speech, Whisper and Parakeet, with 33 Whisper
  builds and 6 Parakeet builds to choose from.
- **Three processing modes.** Verbatim keeps your words; Polished fixes casing,
  whitespace and fillers deterministically; Rewrite uses on-device Apple
  Intelligence on macOS 26+.
- **Insertion that fails safely.** The transcript is copied before anything is
  typed, so a read-only field or a focus change never loses it.
- **Searchable history.** SQLite FTS5, filters by source app and type, text only,
  no voice archive.
- **Live typing.** With Apple Speech, words appear in the target app while you
  speak.
- **A dictionary that works both ways.** Manual words respell matching text and
  are hinted to Whisper; every finished dictation teaches it new words (on by
  default, and it can be switched off).
- **A local API.** Off by default, loopback-only, bearer token on every request.
- **Quiet by design.** No telemetry, no cloud engines, no background uploads.

## Platform support

| | macOS | Windows |
| --- | --- | --- |
| Minimum | macOS 13, Apple Silicon | Windows 10/11, x64 |
| Engines | Apple Speech, Whisper, Parakeet | Whisper, Parakeet |
| Acceleration | Metal | CUDA or CPU |
| Rewrite | Apple Intelligence (macOS 26+) | — |
| Insertion | Accessibility, with Cmd+V fallback | Native input, with clipboard fallback |
| Live typing | Apple Speech | — |

## Status

2.1.4 is the current release. The core path is implemented and shipping:
`shortcut → capture → transcribe → process → insert → history`.

Not in this version: audio/video imports, per-app profiles, reading surrounding
context, cloud engines (by design), and dashboard customization.

## Build from source

```bash
git clone https://github.com/staraepp/clide_stt.git
cd clide_stt
npm install
npm run app:build -- --debug --bundles app
open src-tauri/target/debug/bundle/macos/clide.app
```

Use the bundled app rather than `npm run app` for anything involving permissions:
macOS grants microphone and Accessibility access to a bundle identity, and the
dev binary does not have a stable one.

On Windows, install Rust, Node, the Visual Studio C++ build tools, LLVM (the
bindings need libclang) and WebView2, then:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build-windows.ps1
```

CUDA 13 is optional; the script builds the CUDA package when it finds `nvcc`, and
`-CpuOnly` builds without it. Parakeet CTC models also want cuDNN 9 for CUDA
(set `CUDNN_PATH`); without it they use the CPU while Whisper and Parakeet TDT
stay on the GPU. See [`docs/windows-port.md`](docs/windows-port.md).

### Tests

```bash
cargo test --manifest-path src-tauri/Cargo.toml
npm run build   # tsc --noEmit + vite build
```

One test is ignored by default because it types into the real machine:

```bash
# types into whatever app is focused — focus TextEdit first
cargo test --manifest-path src-tauri/Cargo.toml -- --ignored insertion_reaches_the_focused_app
```

## Local API

Other apps on the same machine can use Clide through an optional HTTP API. It is
**off by default**; turn it on in Settings → Local API. It listens on
`127.0.0.1` only (never your network), and every request needs the bearer token
shown in Settings (Copy / Regenerate there).

| Endpoint | What it does |
| --- | --- |
| `GET /v1/health` | `{ ok, version, state, engine, mode }` |
| `GET /v1/models` | Installed speech models, usable as `model` below |
| `POST /v1/audio/transcriptions` | Multipart upload: `file` (wav, m4a, mp3, flac, caf, aiff; up to 25 MB, 30 min), optional `model`, `language`, `response_format` (`json` or `text`), `mode` (`verbatim`, `polished`, `rewrite`). Returns `{ "text": "..." }`. It never types anything. |
| `GET /v1/events` | Server-sent events: `state`, `level` (about 30 per second), `partial` (Apple live typing only), `transcript`, `error` |

```bash
TOKEN=...   # from Settings → Local API
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:47815/v1/health

curl -H "Authorization: Bearer $TOKEN" \
  -F file=@meeting.m4a -F response_format=text \
  http://127.0.0.1:47815/v1/audio/transcriptions

curl -N -H "Authorization: Bearer $TOKEN" http://127.0.0.1:47815/v1/events
```

Errors are OpenAI-shaped: `{ "error": { "message", "type", "code" } }`. webm and
ogg uploads get `415` naming the supported formats; a dictation in progress gets
`409`; no installed model gets `503`.

Security: the `Host` header must be `127.0.0.1` or `localhost` with the port
(blocks DNS rebinding); any `Origin` header is refused unless you list it under
"Allowed web origins" (no CORS otherwise); requests are rate limited; the token,
uploaded audio and transcripts are never logged; turning the API off closes the
port immediately. The token lives in Clide's local settings database (not the
Keychain) and is only ever returned by the Settings screen.

## Privacy

Dictation audio is written to a temporary file, transcribed on this machine, and
deleted as soon as the transaction resolves — with a 120-second window kept only
so a failed transcription can be retried without speaking again. History stores
text, never recordings. Nothing is uploaded; the only network traffic is
downloading models you choose, a once-a-day check for new releases, and the
signed update you choose to install. The optional Local API (off by default) only
listens on this machine's loopback interface; it makes no outbound connections.

## How it is built

- **React** (`src/`) renders the dashboard, HUD, history, models and settings.
- **Rust** (`src-tauri/src/`) owns the microphone, global shortcut, on-device
  inference, text insertion, SQLite and the optional API.
- **Tauri 2** connects the two with commands and events.

[`blueprint.md`](blueprint.md) is the product and architecture specification;
[`AGENTS.md`](AGENTS.md) is the engineering guide.

## Credits

[whisper.cpp](https://github.com/ggml-org/whisper.cpp) and
[whisper-rs](https://crates.io/crates/whisper-rs) for local Whisper;
[parakeet-rs](https://crates.io/crates/parakeet-rs) and
[ONNX Runtime](https://onnxruntime.ai) for Parakeet; [Tauri](https://tauri.app)
for the app shell. Models are downloaded from ggerganov, istupakov and
onnx-community on Hugging Face. Apple Speech, Metal and Apple Intelligence come
from macOS.

<p align="center">Made with ♡ by <a href="https://github.com/staraepp">staraepp</a>.</p>
