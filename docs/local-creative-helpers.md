# Local creative helpers

OpenFrame uses its existing editing timeline for each of these actions. A normal undo restores the pre-edit state after a transcript cut or sequence reframe.

| Where | Workflow |
| --- | --- |
| Transcript | Select a dialogue clip and run **Transcribe locally**. Select words and remove them from the timeline, or use **Cut silence and fillers** to apply the configured silence and filler thresholds in one pass. Existing transcripts with evenly distributed timings need to be retranscribed for cuts. |
| Transcript | For video, choose **Detect scenes**, preview detected hard cuts by seeking to them, then split the clip. This detects visual changes with FFmpeg. Fades or gradual transitions can be missed. |
| Transcript | Find a reviewable 30–45 second excerpt from the selected clip using speech density and filler count. Listen to it before using it as a highlight. |
| Captions | **Punch words** and **Slide words** apply animated styles to captions with word timing data. |
| Timeline | Detect beats from the selected music clip. While snapping is on, **Split** uses a beat marker within 120 ms of the playhead. |
| Clip inspector | Mark dialogue clips as **Speech controls ducking**, and music clips as **Music ducks under speech**. The MP4 export uses the dialogue signal to lower music. You can also turn on speech denoise and leveling for individual clips. |
| Advanced | Analyze motion, then reframe an uncropped clip and its sequence to 9:16. The local texture tracker follows a detail when confidence is sufficient. Otherwise OpenFrame centers the crop. Other clips in the sequence may need individual framing. |
| Advanced | Choose denoise with Lanczos scaling or frame interpolation for clips slowed below normal speed. These are FFmpeg export treatments. For color, sample a reference clip or choose an auto look and review the suggested brightness, contrast, and saturation before applying. The preview retains the regular source playback. |

## Piper narration

Run an installed Piper HTTP server bound to the loopback interface. In Transcript, open **Piper narration**, enter text, and choose **Generate and add narration**. OpenFrame validates the returned PCM WAV before adding it at the playhead.

Follow the [Piper HTTP setup guide](https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/API_HTTP.md) and bind the server to `127.0.0.1`. Voice models have their own licenses. OpenFrame uses the voice loaded by the local Piper server.

## Subtitle translation and publishing drafts

Run a local Qwen or compatible model that supports JSON output at `/v1/chat/completions`. Bind it to `127.0.0.1`. In **Transcript → Local model tools**, enter the port and the model name reported by the server. OpenFrame sends only the text needed for the selected operation.

- **Translate clip captions** supports English, Urdu script, and Roman Urdu. It preserves segment timing and replaces caption text in one undoable edit. Translated text uses segment captions because the original audio word timings do not match the translated words.
- **Draft title, description and chapters** uses the selected clip's transcript to prepare editable text. The input is limited to the first 120 caption groups to fit smaller runtimes. Review the wording and chapter selection before publishing.

Neither feature bundles or starts a model server. The default fields are 8080 for the chat endpoint and 5000 for Piper. Use the ports printed by your local servers.

## Local vision, tracking and audio models on Windows

The optional installers are in the repository root. Run the installers for the features you need, open OpenFrame, then select a timeline clip and open **Advanced**. The installers require 64-bit Python 3.12 or 3.13 with the Windows `py` launcher and an internet connection for the initial download. Processing runs locally.

| Installer | What you can do |
| --- | --- |
| `Setup-OpenFrame-Vision.bat` | **Face-aware 9:16** sets crop keyframes from the largest detected frontal face, with the matted foreground as a fallback. **Remove background** uses Robust Video Matting to create a transparent VP9 WebM, with the source audio when present. **Mask faces and plates** creates a pixelated copy. **Track first-frame box** follows a user-specified rectangle using OpenCV CSRT. |
| `Setup-OpenFrame-Tracking.bat` | **Track point with CoTracker3** follows the center of the first-frame box. Set its left, top, width, and height as percentages of the source frame. Select a graphic or another clip and choose **Apply saved motion** to reuse the track. The CPU path handles up to six seconds per run. CoTracker3 is an optional noncommercial provider. [CoTracker license](https://github.com/facebookresearch/co-tracker/blob/82e02e8029753ad4ef13cf06be7f4fc5facdda4d/LICENSE.md) |
| `Setup-OpenFrame-Stems.bat` | **Separate vocals and backing** uses the Demucs `htdemucs` model to add two WAV files to Media. The CPU installer downloads PyTorch. |
| `Setup-OpenFrame-Enhancement.bat` | **Clean speech with DeepFilterNet** adds a denoised WAV. **Reduce room echo** uses weighted prediction error to reduce speech reflections in segments of 0.5–30 seconds. Results vary with the room and recording. **Upscale 4× with Real-ESRGAN** restores frames at four times the prepared input dimensions. **Create 2× slow motion with RIFE** interpolates frames and slows accompanying audio. The two video tools use Vulkan and accept segments up to eight seconds. |

The vision and audio processing tools accept segments up to two minutes unless the table lists a smaller limit. Real-ESRGAN prepares input up to 480 pixels on the longest side at 12 fps. RIFE prepares input up to 640 pixels on the longest side at 24 fps. Derived clips appear in Media and leave the source file intact. Move a derivative onto the timeline to use it. For a transparent clip, place the WebM on a video track above the replacement background.

Face and plate masking can miss profiles, occlusions, small plates, or one of several subjects in a frame. Review the entire derivative before publishing sensitive footage. Frames without a detection are pixelated across the full image. CoTracker3 returns the point samples it sees, so review any movement where the subject becomes occluded. For clips with no detectable face or foreground subject, use the tracked-detail or center reframe in Advanced.
