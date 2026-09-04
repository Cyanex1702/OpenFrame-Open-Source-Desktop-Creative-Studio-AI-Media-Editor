# FFmpeg build input

OpenFrame uses `ffmpeg.exe` and `ffprobe.exe` for local media analysis and export. The executables are deliberately not committed because each exceeds GitHub's normal per-file limit.

1. Obtain a trusted Windows FFmpeg build containing both tools and review its license.
2. Add its `bin` directory to `PATH`.
3. Run `powershell -ExecutionPolicy Bypass -File scripts/setup-ffmpeg.ps1` from the repository root.

You may instead pass explicit `-FfmpegPath` and `-FfprobePath` arguments. The script copies both executables into this directory. These local copies are ignored by Git but are included by Tauri when building the installer.

`README.txt`, `LICENSE`, and `SHA256SUMS.txt` describe the pinned build used for the official OpenFrame 0.13.0 package. A different trusted build may produce different hashes.
