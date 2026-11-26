<div align="center">

# 🎬 OpenFrame

### Local-first video editing, visual design, and private AI — built for your desktop.

**Create locally. Process natively. Keep your media on your machine.**

<p>
  <img alt="Version" src="https://img.shields.io/badge/version-0.13.0-informational?style=for-the-badge" />
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-informational?style=for-the-badge" />
  <img alt="License" src="https://img.shields.io/badge/license-Community%20Non--Commercial%20v1.0-important?style=for-the-badge" />
</p>
<p>
  <img alt="React" src="https://img.shields.io/badge/React-19-61DAFB?style=flat-square&logo=react&logoColor=black" />
  <img alt="TypeScript" src="https://img.shields.io/badge/TypeScript-local%20UI-3178C6?style=flat-square&logo=typescript&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-native%20core-000000?style=flat-square&logo=rust&logoColor=white" />
  <img alt="Tauri" src="https://img.shields.io/badge/Tauri-2-24C8DB?style=flat-square&logo=tauri&logoColor=white" />
  <img alt="FFmpeg" src="https://img.shields.io/badge/FFmpeg-native%20media-007808?style=flat-square&logo=ffmpeg&logoColor=white" />
  <img alt="whisper.cpp" src="https://img.shields.io/badge/AI-whisper.cpp-7B61FF?style=flat-square" />
</p>

**No account required · No subscription required for permitted non-commercial use · No ads · No cloud upload required**

[Features](#-feature-overview) • [Architecture](#-architecture) • [Local AI](#-local-ai-not-cloud-ai) • [Run locally](#-running-openframe-locally) • [License](#-license)

</div>

---

## ✨ What is OpenFrame?

**OpenFrame** is a local-first Windows desktop video editor and visual-design studio built with **React, TypeScript, Rust, Tauri, FFmpeg, and whisper.cpp**.

It combines multitrack video editing, audio tools, visual design, local AI transcription, and native media processing in a single desktop application.

> **Privacy is part of the architecture, not an optional mode.** Project media does not need to be uploaded to an OpenFrame server, and supported AI transcription can run locally.

### At a glance

| | OpenFrame approach |
|---|---|
| 🧠 **AI** | Local speech-to-text through `whisper.cpp` |
| 🔒 **Privacy** | Project media can stay on your computer |
| 📴 **Offline workflow** | Editing, native processing, export, and installed AI models can work locally |
| 🎬 **Video** | Multitrack timeline with native FFmpeg processing |
| 🎨 **Design** | Multi-page SVG-based visual-design workspace |
| 🔊 **Audio** | Real decoded waveforms, mixing, fades, beat detection, and voice-over |
| 💾 **Projects** | Multiple sequences, autosave, recovery, and non-destructive editing |
| 📜 **Licensing** | Source-available; non-commercial use permitted under the Community Non-Commercial License v1.0 |

---

## 🚀 Why OpenFrame?

Many creative workflows increasingly depend on cloud services, subscriptions, accounts, and remote AI APIs. OpenFrame explores a different path:

- 🧠 **Local AI** — speech-to-text transcription powered by `whisper.cpp`
- 🔒 **Privacy-first** — project media does not need to be uploaded to a server
- 📴 **Offline capable** — editing, FFmpeg processing, export, and installed AI models can work locally
- 🖥️ **Native desktop application** — Tauri and Rust provide native filesystem and media capabilities
- 🎬 **Real media processing** — FFmpeg/FFprobe power analysis, compositing, audio processing, and export
- 🎨 **Unified creative workflow** — video editing and visual design live inside the same project environment
- 🔍 **Inspectable software** — source is available for permitted use, study, modification, and redistribution under the project license

---

## 📊 Feature overview

The chart below counts the **explicit capability items documented in this README**. It is a documentation inventory, not a performance benchmark or a claim that one category is more important than another.

```mermaid
pie showData
    title Documented capability inventory
    "Timeline editing" : 18
    "Audio mixing" : 11
    "Voice-over" : 7
    "Design tools" : 18
    "Image adjustments" : 16
    "Templates & reusable design" : 13
    "Native media operations" : 24
```

### Creative workflow map

```mermaid
flowchart LR
    A[Import media] --> B[Edit on multitrack timeline]
    A --> C[Create in visual design studio]
    B --> D[Audio mix & voice-over]
    C --> B
    B --> E[Local transcription]
    D --> F[Native FFmpeg export]
    E --> B
    F --> G[Local output]

    H[Autosave & recovery] -. protects .-> B
    H -. protects .-> C
```

---

## 🧠 Local AI, not cloud AI

One of OpenFrame's core goals is to make useful AI features available **without requiring users to send their media to a remote API**.

See [Local creative helpers](docs/local-creative-helpers.md) for transcript editing, captions and local model setup. The Windows installers enable transparent video backgrounds, face-aware vertical framing, object tracking, privacy masks, vocal separation, speech cleanup, upscaling and slow motion on compatible hardware.

### Local Whisper transcription

OpenFrame integrates with **whisper.cpp** for local speech-to-text transcription. Users can install supported Whisper models and perform transcription directly on their own computer.

```mermaid
flowchart LR
    A[Choose model] --> B[Review model information]
    B --> C[Explicit download]
    C --> D[Temporary local file]
    D --> E{Checksum valid?}
    E -- Yes --> F[Install model]
    E -- No --> G[Reject download]
    F --> H[Extract audio locally]
    H --> I[Run transcription locally]
    I --> J[Return transcript to project]
```

The workflow is designed around explicit, inspectable local dependencies:

1. Choose a supported Whisper model.
2. Review information about the model before installation.
3. Download the model only after an explicit user action.
4. Write the download to a temporary local file.
5. Verify the model checksum.
6. Install only a successfully verified model.
7. Extract audio and run inference locally.

**Source media is not uploaded for transcription.**

OpenFrame currently supports a local model workflow around Whisper Tiny, Base, and multilingual model options.

> OpenFrame integrates and runs existing Whisper models locally; it does not claim to train or develop the Whisper model itself.

---

## 📴 Offline-first architecture

OpenFrame is designed so the main creative workflow can remain on the user's machine.

**Local operations include:**

`Video editing` · `Audio editing` · `Media probing` · `FFmpeg processing` · `Video export` · `Waveform generation` · `Proxy generation` · `Voice-over recording` · `Motion analysis` · `Whisper transcription` · `Project saving` · `Autosave & recovery`

There is no requirement to create an OpenFrame account to edit a project. Once optional AI model/runtime dependencies have been installed, the core media and transcription workflows can operate locally.

---

# 🎬 Video editing

## Multitrack timeline

OpenFrame uses a layered editing timeline rather than a simple single-track editor.

<details open>
<summary><strong>Timeline capabilities</strong></summary>

- Multiple video tracks
- Image overlay tracks
- Multiple audio tracks
- Drag-and-drop media placement
- Clip trimming and splitting
- Linked video/audio clips
- Ripple delete
- Roll editing
- Slip editing
- Slide editing
- Track locking
- Track visibility
- Track mute and solo
- Track reordering and renaming
- Overlapping clips
- Picture-in-picture layouts
- Opacity and blend modes
- Rectangle and ellipse masks

</details>

Visual layers are composited in track order while multiple audio sources can be mixed together.

## 🧩 Compound clips

Multiple clips can be grouped into an editable nested sequence. Compound clips preserve linked clip groups and local timing, can be reopened and edited, preview as nested content, and are recursively flattened for native export.

## 🎞️ Multiple sequences

A single OpenFrame project can contain multiple independent sequences. Sequences can be **created, renamed, switched, duplicated, and deleted**.

Each sequence maintains its own tracks, captions, markers, timing, dimensions, and editing state.

---

# 🔊 Audio

## Editing & mixing

OpenFrame uses real decoded audio data rather than placeholder waveforms.

| Capability | Support |
|---|:---:|
| Source-derived audio waveforms | ✅ |
| Track gain and stereo pan | ✅ |
| Mute and solo | ✅ |
| Live peak meters | ✅ |
| Clip fades | ✅ |
| Multiple simultaneous audio sources | ✅ |
| Beat detection | ✅ |
| Timeline markers and snapping | ✅ |

Beat detection analyzes a local audio energy envelope to identify transients and estimate tempo.

## 🎙️ Local voice-over recording

OpenFrame can request microphone permission, record locally, display an active recording timer, apply browser/WebView audio processing where available, save recordings into local application data, import them as project assets, and insert them onto a dedicated voice-over track at the playhead.

**Recorded audio is not uploaded.**

---

# 🎨 Visual design studio

OpenFrame includes a multi-page **SVG-based canvas** alongside the video editor.

### Creation tools

`Text` · `Images` · `Rectangles` · `Ellipses` · `Stars` · `Arrows` · `Freehand paths` · `Image frames`

### Layer & style controls

`Layer ordering` · `Locking` · `Visibility` · `Duplication` · `Rotation` · `Opacity` · `Stroke` · `Solid/gradient fills` · `Blend modes` · `Cropping`

### Image adjustments

`Brightness` · `Contrast` · `Exposure` · `Saturation` · `Vibrance` · `Temperature` · `Tint` · `Highlights` · `Shadows` · `Sharpening` · `Blur` · `Grayscale` · `Sepia` · `Vignette` · `Pixelation` · `Glow`

Designs can be exported locally as **PNG, JPEG, or WebP**, and design assets can also be used inside the video-editing workflow.

---

## 🧰 Templates & reusable designs

OpenFrame's local creation system supports:

- Social-media presets
- YouTube-oriented designs
- Square posts and stories
- Posters
- Presentation layouts
- Multiple pages/scenes
- Reusable text styles
- User-created templates
- Reusable graphics
- Asset favorites
- Local project template libraries
- Versioned community-pack files

Community packs remain local and inspectable rather than depending on an opaque remote marketplace.

---

# ⚙️ Native media engine

OpenFrame uses **FFmpeg and FFprobe** through its Rust desktop backend for real media operations.

```mermaid
flowchart TD
    P[Project timeline] --> R[Rust / Tauri media layer]
    R --> Probe[FFprobe media probing]
    R --> Decode[Audio decoding & waveform analysis]
    R --> Proxy[Proxy generation]
    R --> Motion[Motion analysis]
    R --> Audio[Audio extraction & mixing]
    R --> Graph[FFmpeg filter graph]
    Graph --> Export[Native media export]
```

### Native media operations

- Media probing
- Timeline export
- Audio decoding
- Waveform analysis
- Proxy generation
- Audio extraction
- Motion analysis
- Local transcription preparation
- Layer compositing
- Audio mixing

### Export filter graph capabilities

- Trimming
- Speed changes
- Reverse/freeze behavior
- Transform animation
- Color adjustments
- Effects
- LUTs
- Masks
- Opacity
- Tracking data
- Transitions
- Captions
- Audio fades
- Audio mixing

Unsupported hardware encoding can fall back to software H.264 encoding.

---

# 🛡️ Non-destructive editing, privacy & security

### Non-destructive by design

**Original source files are not modified.** Generated data such as proxies and temporary transcription audio use separate files and paths. Projects store editing decisions rather than destructively rewriting the original media.

### Security-oriented design decisions

- Project media does not need to be uploaded to OpenFrame servers
- Whisper inference can execute locally
- Models are downloaded only after explicit user interaction
- Downloaded model files are checksum-verified
- Source media is not modified
- Rust validates project data at the native boundary
- Native child processes are invoked using argument arrays rather than shell command strings
- The initial plugin SDK is declarative rather than allowing arbitrary executable plugin code

> OpenFrame is under active development. Security-sensitive functionality should continue to be reviewed as the project evolves.

---

# 🏗️ Architecture

OpenFrame combines a web-style interface with a native desktop core.

```mermaid
flowchart TB
    subgraph UI[React + TypeScript UI]
        Timeline[Timeline]
        Design[Design Studio]
        Models[Model Center]
        Captions[Captions]
        Mixer[Audio Mixer]
        State[Project State]
    end

    UI -->|Typed Tauri commands| Core

    subgraph Core[Rust / Tauri Core]
        Validation[Validation]
        Persistence[Persistence]
        IO[Native I/O]
        Media[Media Processing]
        AI[Local AI Workflows]
    end

    Core --> FF[FFmpeg / FFprobe]
    Core --> Whisper[whisper.cpp]
```

This separation keeps privileged filesystem and process operations in the native Rust layer while React/TypeScript handles the editing experience. Long-running native processing is kept away from the main Tauri UI thread.

---

# 🧱 Technology stack

| Layer | Technology |
|---|---|
| **Frontend** | React 19, TypeScript, Vite |
| **Testing** | Vitest, Testing Library |
| **Desktop / native** | Rust, Tauri 2 |
| **Media** | FFmpeg, FFprobe |
| **Local AI** | whisper.cpp + local Whisper speech-to-text models |
| **Model safety** | Local model management + checksum verification |

---

# 💻 Running OpenFrame locally

## Requirements

OpenFrame currently targets **Windows 10/11 x64**.

Development requires:

- Node.js 20+
- Rust stable
- `x86_64-pc-windows-msvc` Rust target
- Microsoft Visual Studio C++ Build Tools
- WebView2 Runtime
- Git LFS for repositories containing the bundled FFmpeg binaries

## Clone

```bash
git lfs install
git clone <repository-url>
cd openframe
```

Replace `<repository-url>` with the actual OpenFrame repository URL.

## Install frontend dependencies

```bash
npm install
```

## Start the desktop application

```bash
npm run tauri:dev
```

## Run the web UI only

```bash
npm run dev
```

> Browser mode is useful for frontend development, but native filesystem, FFmpeg, and other desktop functionality require the Tauri application.

---

# 🧪 Tests & verification

```bash
# Frontend tests
npm test

# Build and type-check the frontend
npm run build:web

# Rust tests
cargo test --manifest-path src-tauri/Cargo.toml

# Clippy with warnings treated as errors
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

---

# 📦 Building the Windows application

```bash
npm run tauri:build
```

Tauri creates the Windows bundle from the production frontend and native Rust application. FFmpeg and FFprobe are bundled as application resources for native media processing.

> ⚠️ Current development installers may be unsigned and can therefore trigger Windows reputation/security warnings.

---

# 🗂️ Project structure

```text
openframe/
├── assets/                  # Project assets
├── docs/                    # Architecture and feature documentation
├── examples/                # Example/community resources
├── scripts/                 # Development/build utilities
├── src/                     # React + TypeScript frontend
├── src-tauri/               # Rust/Tauri desktop backend
│   ├── src/
│   ├── Cargo.toml
│   ├── Cargo.lock
│   └── tauri.conf.json
├── tests/                   # Tests
├── vendor/
│   └── ffmpeg/              # Native FFmpeg/FFprobe runtime
├── package.json
├── package-lock.json
├── tsconfig.json
└── vite.config.ts
```

Generated dependencies, build output, installers, caches, and temporary test artifacts are intentionally excluded from source control.

---

# 📍 Current status

### Version **0.12.0**

OpenFrame is actively developed. Current functionality includes substantial working editing, design, native media-processing, local transcription, sequence, compound-clip, audio, voice-over, autosave, and recovery workflows.

It is **not intended to claim complete feature parity with established commercial editors**.

### Candidate future work

```mermaid
flowchart LR
    Now[OpenFrame 0.12.0] --> Jobs[Background jobs<br/>progress + cancellation]
    Now --> Cache[Advanced caching]
    Now --> GPU[GPU-backed preview compositing]
    Now --> Segment[Advanced segmentation<br/>& background tools]
    Now --> Plugins[Expanded plugin sandboxing]
    Now --> Release[Production signing<br/>& update infrastructure]
    Now --> Pro[Additional professional<br/>editing workflows]
```

---

# 💡 Philosophy

> **Creative software — including AI-powered creative software — should be able to run on your computer, respect your files, and remain accessible without forcing you into a subscription or cloud workflow.**

OpenFrame aims to keep powerful media and AI workflows **local, transparent, inspectable, and accessible for permitted community and non-commercial use**.

---

# 📜 License

OpenFrame is **source-available** under the **Community Non-Commercial License v1.0**.

### ✅ Permitted under the license

Subject to the license terms, OpenFrame may be used, studied, modified, forked, and redistributed for **personal, educational, academic, research, evaluation, hobby, and other non-commercial uses**.

### 🚫 Commercial use requires permission

Commercial use is **not permitted** unless you have prior written authorization or a separate commercial license from **Cyanex**. This includes uses such as paid products or services, SaaS/hosted offerings, paid customer services, and qualifying internal for-profit business use.

For the complete terms, see [`LICENSE`](LICENSE).

Third-party components — including FFmpeg, models, runtimes, codecs, templates, plugins, fonts, media, and community packs — remain subject to their respective licenses and terms.

See also [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).

### Commercial licensing

For commercial deployment, enterprise licensing, SaaS use, paid services, special permissions, or other licensing inquiries:

- **Copyright holder:** Cyanex
- **Email:** `maliksaad277@email.com`
- **GitHub:** [Cyanex1702](https://github.com/Cyanex1702)

---

# 🤝 Contributing

Contributions, bug reports, ideas, documentation improvements, and experimentation are welcome.

1. Fork the repository.
2. Create a feature branch.
3. Make and test your changes.
4. Submit a pull request describing what changed and why.

By intentionally submitting a contribution for inclusion in OpenFrame, contributors should review the **Contributions** section of the Community Non-Commercial License v1.0, including the rights granted to Cyanex for submitted contributions.

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for additional information.

---

<div align="center">

## Built with

**React · TypeScript · Rust · Tauri · FFmpeg · whisper.cpp**

### Local AI. Local media. Your machine.

<sub>OpenFrame is source-available under the Community Non-Commercial License v1.0. Commercial use requires separate authorization.</sub>

</div>
