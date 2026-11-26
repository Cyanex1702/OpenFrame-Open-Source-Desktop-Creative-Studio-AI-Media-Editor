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
