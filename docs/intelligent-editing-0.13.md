# OpenFrame 0.13.0 - Intelligent Editing Foundations

This release is the dependency-first implementation slice for OpenFrame's intelligent editing milestone. It turns shared infrastructure and the first user-facing intelligent workflows into real, local-first features without pretending that later segmentation, depth, ControlNet, auto-reframe, and multicam stages are already complete.

## Architecture audit

The audit found reusable foundations in the existing editor: multi-track and linked editing, ripple/trim operations, multiple sequences, captions, waveform and beat analysis, basic proxies, motion points, local models, declarative plugins, autosave, and native FFmpeg export.

The missing shared layer was job lifecycle, stable cache identity, reusable analysis objects, and a safe structured action interface. Heavy tools invoked native commands directly, analysis ownership was feature-specific, transcript data was represented only as display captions, and proxy output was fixed beside the source file.

## Implemented in 0.13.0

- A shared background-task manager for analysis, transcription, proxy, media, export, and model work with queued/running/completed/failed/cancelled states, progress/details, retry, cancellation, deduplication, history, and a global task center.
- A secure native analysis cache under OpenFrame application cache data. Cache identity combines a source fingerprint, processor ID/version, and parameter set. Corrupt entries are discarded and cache clearing is restricted to computed app-owned files.
- Cached waveform/beat analysis and cached configurable silence detection.
- Project schema v2 with additive reusable analyses, transcripts, trackingData, and imageGuides collections. Native loading accepts schema 1 and 2; frontend normalization migrates legacy projects to schema 2 with neutral defaults.
- A dedicated transcript editor that transcribes locally, builds searchable word timing data, follows the playhead, seeks on word click, supports configurable filler review, and removes reviewed words through non-destructive timeline range edits.
- Silence cleanup with threshold, minimum duration, breath preservation, review checkboxes, ripple choice, and crossfade handles before application.
- A reusable non-destructive timeline range-removal primitive that maps source timings through speed/reverse timing, preserves source files, splits linked clips, adjusts local keyframes/speed points, and shifts captions/markers when ripple is enabled.
- Animated captions with Classic, Bold, Minimal, and Boxed presets; line, phrase-highlight, and one-word modes; active-word color; pop, fade, and slide-up preview/export behavior; and safe-margin controls in the schema.
- Proper proxies in an application-owned cache with source/config invalidation, 540/720/960 resolution choices, small/balanced/high quality, manual or automatic generation, task-center visibility, and source-only final export.
- Reusable tracking records in project trackingData while maintaining the existing clip compatibility view used by preview/export.
- An allow-listed structured editor action registry plus Ctrl+K command palette. It can run deterministic timeline/track/sequence/panel actions and search local assets, clips, captions, transcript segments, and markers. Unknown action IDs are rejected.
- Cache status and safe cache clearing in the task center.

## Security and local-first behavior

No new network service is required. Transcription and FFmpeg analysis remain local. The action layer cannot execute arbitrary shell commands, arbitrary file paths, or unknown action IDs. Cache filenames are derived internally from SHA-256 keys, and clearing only removes known cache extensions within OpenFrame's own analysis directory. Source media is read-only.

## Verification

- 56 frontend unit and interaction tests pass.
- 14 native Rust tests pass, including cache security/identity, real proxy generation, media probing, motion analysis, project/export logic, model/plugin validation, and playable FFmpeg export.
- TypeScript typecheck and Vite production build pass.
- Rust formatting, Clippy with warnings denied, release tests, bundled-resource checks, and installer packaging are covered by the release verifier.

## Remaining dependency order

The next incremental slices should build on this release in this order:

1. Adjustment layers and reusable tracking application UI.
2. Smart masks/segmentation with temporal propagation and cached mask artifacts.
3. Image analysis guides: depth, edges, pose, normals, then editable guide controls.
4. Depth-aware image tools and parallax animation.
5. Image-only ControlNet integration through the existing local model manager and guide schema.
6. Auto reframe using reusable tracking/segmentation.
7. Local media indexing extensions for OCR and richer visual tags.
8. Multicam grouping, synchronization, angle switching, and flattening.
9. Plugin SDK contribution types for actions, panels, analyzers, guides, masks, model providers, and export hooks.

Each slice must keep manual editing usable without models, expose review before destructive-looking operations, remain non-destructive until export, and include real preview/export tests.