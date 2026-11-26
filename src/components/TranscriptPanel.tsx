import { useEffect, useMemo, useRef, useState } from "react";
import { Captions, Cpu, Search, Scissors, Sparkles, VolumeX } from "lucide-react";
import { detectScenes, detectSilences, generateNarration, localTextAssist, pickTranscriptionModel, transcribeLocal, type SilenceAnalysis } from "../lib/native";
import { runBackgroundTask } from "../lib/jobs";
import { parseCaptionFile } from "../lib/captions";
import { addAssetToTimeline, id, removeTimelineRanges, SECOND, sourceTimeAt, splitItem, timelineTimeForSource, touch } from "../lib/project";
import { captionsForTimeline, groupWordCues, suggestDialogueHighlight, DEFAULT_FILLER_TERMS, isFillerWord, stableParametersHash, transcriptFromCaptions, transcriptWords } from "../lib/transcript";
import type { AnalysisReference, OpenFrameProject, TimelineItem, TranscriptDocument, TranscriptWord } from "../types/project";

interface Props { project: OpenFrameProject; item?: TimelineItem; playheadUs: number; onProject: (project: OpenFrameProject) => void; onSeek: (timeUs: number) => void; onStatus: (status: string) => void; }

export function TranscriptPanel({ project, item, playheadUs, onProject, onSeek, onStatus }: Props) {
  const projectRef = useRef(project); useEffect(() => { projectRef.current = project; }, [project]);
  const itemRef = useRef(item);
  itemRef.current = item;
  const asset = project.assets.find((value) => value.id === item?.assetId);
  const document = project.transcripts.find((value) => value.assetId === asset?.id && value.itemId === item?.id)
    ?? project.transcripts.find((value) => value.assetId === asset?.id && value.sequenceId === project.sequence.id);
  const words = transcriptWords(document).filter((word) => item && word.endUs > item.sourceInUs && word.startUs < item.sourceOutUs);
  const timed = document?.processorVersion === "2";
  const [piperPort, setPiperPort] = useState(5000);
  const [narration, setNarration] = useState("");
  const [narrating, setNarrating] = useState(false);
  const [modelPort, setModelPort] = useState(8080);
  const [modelName, setModelName] = useState("");
  const [translation, setTranslation] = useState("translate-ur");
  const [draft, setDraft] = useState("");
  const [modelBusy, setModelBusy] = useState(false);
  const [sceneCuts, setSceneCuts] = useState<number[]>([]);
  const [highlight, setHighlight] = useState<{startUs:number; endUs:number}>();
  const [query, setQuery] = useState(""), [fillerText, setFillerText] = useState(DEFAULT_FILLER_TERMS.join(", "));
  const fillerTerms = useMemo(() => fillerText.split(",").map((value) => value.trim()).filter(Boolean), [fillerText]);
  const [selectedWordIds, setSelectedWordIds] = useState<string[]>([]), [silence, setSilence] = useState<SilenceAnalysis>(), [selectedSilences, setSelectedSilences] = useState<string[]>([]);
  const [thresholdDb, setThresholdDb] = useState(-40), [minimumMs, setMinimumMs] = useState(500), [preserveMs, setPreserveMs] = useState(120), [crossfadeMs, setCrossfadeMs] = useState(30), [ripple, setRipple] = useState(true);
  useEffect(() => { setSelectedWordIds([]); setSilence(undefined); setSelectedSilences([]); setHighlight(undefined); setSceneCuts([]); }, [item?.id]);
  const visibleWords = words.filter((word) => !word.removed && (!query || word.text.toLocaleLowerCase().includes(query.toLocaleLowerCase())));
  const selected = new Set(selectedWordIds);
  const activeSourceUs = item ? sourceTimeAt(item, playheadUs) : -1;

  async function transcribe() {
    if (!asset || !item) { onStatus("Select an audio or video clip to transcribe"); return; }
    let modelPath = projectRef.current.settings.transcriptionModelPath;
    if (!modelPath) modelPath = await pickTranscriptionModel();
    if (!modelPath) { onStatus("Choose a local transcription model first"); return; }
    onStatus("Transcription queued in the background");
    try {
      const output = await runBackgroundTask({ kind: "transcription", label: "Transcribe " + asset.name, detail: "Running locally with whisper.cpp", dedupeKey: "transcript:" + asset.id + ":" + modelPath,
        run: async ({ signal, report }) => { report(undefined, "Preparing local transcription"); const result = await transcribeLocal(asset.path, modelPath as string, "auto", false, true); if (signal.aborted) throw new DOMException("Task cancelled", "AbortError"); report(.9, "Building searchable word timings"); return result; } });
      if (projectRef.current.sequence.id !== project.sequence.id || itemRef.current?.id !== item.id) { onStatus("Selected clip changed during transcription"); return; }
      const sourceCaptions = groupWordCues(parseCaptionFile(output)), transcript = transcriptFromCaptions(asset.id, projectRef.current.sequence.id, item.id, sourceCaptions, "whisper-local", "2"), timelineCaptions = captionsForTimeline(transcript, item), current = projectRef.current;
      const reference: AnalysisReference = { id: id("analysis"), assetId: asset.id, kind: "transcript", processorId: transcript.processorId, processorVersion: transcript.processorVersion, parametersHash: stableParametersHash({ model: modelPath.split(/[\\/]/).at(-1) }), sourceFingerprint: String(asset.sizeBytes ?? 0) + ":" + asset.durationUs, createdAt: new Date().toISOString(), status: "current", summary: { segments: transcript.segments.length, words: transcriptWords(transcript).length } };
      onProject(touch({ ...current, settings: { ...current.settings, transcriptionModelPath: modelPath }, transcripts: [...current.transcripts.filter((value) => !(value.assetId === asset.id && value.itemId === item.id)), transcript], analyses: [...current.analyses.filter((value) => !(value.assetId === asset.id && value.kind === "transcript")), reference], sequence: { ...current.sequence, captions: [...current.sequence.captions.filter((caption) => caption.endUs <= item.startUs || caption.startUs >= item.startUs + item.durationUs), ...timelineCaptions].sort((left, right) => left.startUs - right.startUs) } }));
      onStatus("Transcript ready · " + transcriptWords(transcript).length + " searchable words");
    } catch (error) { if (!(error instanceof DOMException && error.name === "AbortError")) onStatus("Local transcription failed: " + message(error)); }
  }

  async function analyzeSilence() {
    if (!asset || !item || asset.kind === "image") { onStatus("Select a video or audio clip first"); return; }
    onStatus("Silence analysis queued in the background");
    try {
      const result = await runBackgroundTask({ kind: "analysis", label: "Detect silence in " + asset.name, detail: thresholdDb + " dB · at least " + minimumMs + " ms", dedupeKey: "silence:" + asset.id + ":" + thresholdDb + ":" + minimumMs,
        run: async ({ signal, report }) => { report(undefined, "Decoding audio locally"); const value = await detectSilences(asset.path, thresholdDb, minimumMs); if (signal.aborted) throw new DOMException("Task cancelled", "AbortError"); return value; } });
      setSilence(result); setSelectedSilences(result.ranges.map((_, index) => String(index)));
      const current = projectRef.current;
      const reference: AnalysisReference = { id: id("analysis"), assetId: asset.id, kind: "silence", processorId: "silence-detection", processorVersion: result.processorVersion, parametersHash: stableParametersHash({ thresholdDb, minimumMs }), sourceFingerprint: result.sourceFingerprint, artifactKey: result.cacheKey, createdAt: new Date().toISOString(), status: "current", summary: { ranges: result.ranges.length, thresholdDb, minimumMs } };
      onProject(touch({ ...current, analyses: [...current.analyses.filter((value) => !(value.assetId === asset.id && value.kind === "silence")), reference] }));
      onStatus("Found " + result.ranges.length + " reviewable silent range" + (result.ranges.length === 1 ? "" : "s"));
    } catch (error) { if (!(error instanceof DOMException && error.name === "AbortError")) onStatus("Silence detection failed: " + message(error)); }
  }

  function applyWordRemoval() {
    if (!item || !document || !timed || !selectedWordIds.length) return;
    const picked = words.filter((word) => selected.has(word.id) && !word.removed), ranges = picked.map((word) => sourceToTimelineRange(item, word.startUs, word.endUs)), current = projectRef.current;
    const edited = removeTimelineRanges(current, item.id, ranges, { ripple, crossfadeUs: crossfadeMs * 1000 }), transcripts = edited.transcripts.map((value) => value.id === document.id ? markRemoved(value, selected) : value);
    if (edited === current) { onStatus("No editable ranges on this clip"); return; }
    onProject(touch({ ...edited, transcripts })); setSelectedWordIds([]);
    onStatus("Removed " + picked.length + " word" + (picked.length === 1 ? "" : "s") + " from the timeline" + (ripple ? " and closed the gaps" : ""));
  }
  function applySilenceRemoval() {
    if (!item || !silence) return;
    const chosen = new Set(selectedSilences), preserveUs = preserveMs * 1000;
    const ranges = silence.ranges.flatMap((range, index) => { if (!chosen.has(String(index))) return []; const start = range.startUs + preserveUs, end = range.endUs - preserveUs; return end - start >= 20_000 ? [sourceToTimelineRange(item, start, end)] : []; });
    onProject(removeTimelineRanges(projectRef.current, item.id, ranges, { ripple, crossfadeUs: crossfadeMs * 1000 })); setSelectedSilences([]);
    onStatus("Applied " + ranges.length + " reviewed silence cut" + (ranges.length === 1 ? "" : "s") + " with " + crossfadeMs + " ms handles");
  }
  async function cutSilenceAndFillers() {
    if (!item || !asset || !document || !timed) return;
    const sequenceId = project.sequence.id;
    try {
      const result = await runBackgroundTask({
        kind: "analysis", label: "Find silence and filler cuts",
        run: ({ signal }) => { signal.throwIfAborted(); return detectSilences(asset.path, thresholdDb, minimumMs); },
      });
      const current = projectRef.current;
      const currentItem = current.sequence.tracks.flatMap((track) => track.items).find((clip) => clip.id === item.id);
      if (current.sequence.id !== sequenceId || !currentItem || currentItem.assetId !== asset.id || itemRef.current?.id !== item.id) return;
      const fillerIds = new Set(words.filter((word) => !word.removed && isFillerWord(word, fillerTerms)).map((word) => word.id));
      const preserveUs = preserveMs * 1000;
      const ranges = [
        ...result.ranges.flatMap(({ startUs, endUs }) => endUs - startUs > preserveUs * 2 ? [sourceToTimelineRange(currentItem, startUs + preserveUs, endUs - preserveUs)] : []),
        ...words.filter((word) => fillerIds.has(word.id)).map((word) => sourceToTimelineRange(currentItem, word.startUs, word.endUs)),
      ];
      const updated = removeTimelineRanges(current, item.id, ranges, { ripple, crossfadeUs: crossfadeMs * 1000 });
      if (updated === current) { onStatus("No editable silence or filler ranges found"); return; }
      onProject(touch({ ...updated, transcripts: updated.transcripts.map((doc) => doc.id === document.id ? markRemoved(doc, fillerIds) : doc) }));
      onStatus("Cut silence and filler words. Undo restores the original edit.");
    } catch (error) { onStatus("Cleanup failed: " + message(error)); }
  }

  function keepHighlight() {
    if (!item || !highlight) return;
    const current = projectRef.current;
    const range = sourceToTimelineRange(item, highlight.startUs, highlight.endUs);
    const edited = removeTimelineRanges(current, item.id, [
      { startUs: item.startUs, endUs: range.startUs },
      { startUs: range.endUs, endUs: item.startUs + item.durationUs },
    ], { ripple, crossfadeUs: crossfadeMs * 1000 });
    if (edited === current) { onStatus("The selected clip is locked or already matches the suggested range"); return; }
    onProject(edited);
    setHighlight(undefined);
    onSeek(ripple ? item.startUs : range.startUs);
    onStatus("Kept the suggested excerpt. Undo restores the full clip.");
  }

  async function findScenes() {
    if (!item || asset?.kind !== "video") return;
    try {
      const cuts = await runBackgroundTask({ kind: "analysis", label: "Find scene changes", run: () => detectScenes(asset.path) });
      const current = projectRef.current;
      if (current.sequence.id !== project.sequence.id || itemRef.current?.id !== item.id || !current.sequence.tracks.some((track) => track.items.some((clip) => clip.id === item.id))) return;
      const withinClip = cuts.filter((cut) => cut > item.sourceInUs + 100_000 && cut < item.sourceOutUs - 100_000);
      setSceneCuts(withinClip);
      onStatus(withinClip.length + " scene changes to review");
    } catch (error) { onStatus("Scene detection failed: " + message(error)); }
  }

  function splitScenes() {
    if (!item || item.speedPoints.length || item.freezeFrameUs !== undefined) {
      onStatus("Scene splits need a clip without a speed ramp or freeze frame");
      return;
    }
    const current = projectRef.current;
    if (current.sequence.tracks.some((track) => track.locked && track.items.some((clip) => clip.id === item.id || item.linkedItemIds.includes(clip.id)))) {
      onStatus("Unlock the clip and its linked tracks before splitting");
      return;
    }
    const positions = sceneCuts.map((source) => timelineTimeForSource(item, source)).sort((a, b) => b - a);
    const result = positions.reduce((edit, position) => splitItem(edit, item.id, position), current);
    if (result === current) return;
    onProject(result);
    setSceneCuts([]);
    onStatus("Split the clip at " + positions.length + " scene changes");
  }

  async function runLocalText(action: "translate" | "metadata") {
    if (!item || !modelName.trim() || modelBusy) return;
    setModelBusy(true);
    const initial = projectRef.current;
    try {
      if (action === "translate") {
        const captions = initial.sequence.captions.filter((caption) => caption.startUs >= item.startUs && caption.endUs <= item.startUs + item.durationUs);
        if (!captions.length) { onStatus("Generate or import captions for the selected clip first"); return; }
        const translated = await runBackgroundTask({
          kind: "transcription", label: "Translate captions locally",
          run: async ({ signal }) => {
            const entries = new Map<string, string>();
            for (let index = 0; index < captions.length; index += 16) {
              signal.throwIfAborted();
              const batch = captions.slice(index, index + 16);
              const answer = await localTextAssist(modelPort, modelName.trim(), translation, batch.map((caption) => caption.text)) as { translations?: unknown };
              const lines = answer?.translations;
              if (!Array.isArray(lines) || lines.length !== batch.length || lines.some((line) => typeof line !== "string" || !line.trim() || line.length > 2000)) throw new Error("The model did not return one usable translation per caption");
              if (translation === "translate-roman-ur" && lines.some((line) => /[^\p{Script=Latin}]/u.test(String(line).replace(/[^\p{L}]/gu, "")))) throw new Error("The model returned non-Latin text for Roman Urdu. Try another local model.");
              if (translation === "translate-ur" && lines.every((line) => !/\p{Script=Arabic}/u.test(String(line)))) throw new Error("The model did not return Urdu script.");
              batch.forEach((caption, offset) => entries.set(caption.id, lines[offset] as string));
            }
            return entries;
          },
        });
        const current = projectRef.current;
        if (current.sequence.id !== initial.sequence.id || current.sequence.captions !== initial.sequence.captions) {
          onStatus("Captions changed while the model was working. Run translation again.");
          return;
        }
        onProject(touch({ ...current, sequence: { ...current.sequence, captions: current.sequence.captions.map((caption) => {
          const text = translated.get(caption.id);
          return text ? { ...caption, text, words: [], style: { ...caption.style, displayMode: "line" } } : caption;
        }) } }));
        onStatus("Translated captions. Segment timings were preserved.");
      } else {
        if (!document) return;
        const input = document.segments.filter((segment) => segment.endUs > item.sourceInUs && segment.startUs < item.sourceOutUs).map((segment) => ({
          seconds: timelineTimeForSource(item, segment.startUs) / SECOND,
          text: segment.words.filter((word) => !word.removed).map((word) => word.text).join(" "),
        })).slice(0, 120);
        const result = await runBackgroundTask({
          kind: "analysis", label: "Draft chapters and description",
          run: () => localTextAssist(modelPort, modelName.trim(), "metadata", input),
        }) as { title?: unknown; description?: unknown; chapters?: unknown };
        if (typeof result?.title !== "string" || typeof result.description !== "string" || !Array.isArray(result.chapters)) throw new Error("The model did not return a valid draft");
        const chapters = result.chapters.flatMap((entry) => {
          if (typeof entry?.title !== "string" || typeof entry.seconds !== "number") return [];
          const closest = input.reduce<{ distance: number; seconds: number }>((best, cue) => {
            const distance = Math.abs(cue.seconds - entry.seconds);
            return distance < best.distance ? { distance, seconds: cue.seconds } : best;
          }, { distance: Infinity, seconds: 0 });
          return closest.distance <= 1 ? [{ seconds: closest.seconds, title: entry.title }] : [];
        }).sort((a, b) => a.seconds - b.seconds).filter((chapter, index, list) => index === 0 || chapter.seconds !== list[index - 1].seconds)
          .map((chapter) => formatChapterTime(chapter.seconds) + " " + chapter.title);
        setDraft([result.title, result.description, ...chapters].join("\n\n"));
        onStatus("Draft ready for review");
      }
    } catch (error) { onStatus("Local model task failed: " + message(error)); }
    finally { setModelBusy(false); }
  }

  async function addNarration() {
    if (narrating || !narration.trim()) return;
    setNarrating(true);
    const sequenceId = project.sequence.id;
    try {
      const audio = await runBackgroundTask({
        kind: "media", label: "Synthesize Piper narration",
        run: () => generateNarration(piperPort, narration),
      });
      const current = projectRef.current;
      const imported = touch({ ...current, assets: [...current.assets, audio] });
      onProject(current.sequence.id === sequenceId ? addAssetToTimeline(imported, audio, playheadUs).project : imported);
      onStatus("Piper narration generated and added to the project");
    } catch (error) { onStatus("Narration failed: " + message(error)); }
    finally { setNarrating(false); }
  }

  function toggleWord(wordId: string) { setSelectedWordIds((current) => current.includes(wordId) ? current.filter((value) => value !== wordId) : [...current, wordId]); }
  function selectFillers() { setSelectedWordIds(words.filter((word) => !word.removed && isFillerWord(word, fillerTerms)).map((word) => word.id)); }

  return <div className="advanced-panel transcript-panel"><div className="panel-heading"><div><span className="eyebrow">INTELLIGENT EDITING</span><h2>Transcript</h2></div></div>
    <details>
      <summary>Piper narration</summary>
      <p>Start your local Piper HTTP server and add a narration clip at the playhead.</p>
      <label className="select-label">Piper port<input type="number" min="1024" max="65535" value={piperPort} onChange={(event) => setPiperPort(Number(event.target.value))} /></label>
      <label className="select-label">Narration text<textarea rows={4} maxLength={2000} value={narration} onChange={(event) => setNarration(event.target.value)} /></label>
      <button className="wide-action" disabled={narrating || !narration.trim()} onClick={() => void addNarration()}>Generate and add narration</button>
    </details>
    {!item || !asset ? <div className="panel-empty"><Captions size={28} /><strong>Select dialogue media</strong><small>Choose an audio or video clip, then transcribe or detect silence.</small></div> : <>
      <div className="model-status"><Cpu size={14} /><span>{asset.name}</span><b>{document ? words.length + " words indexed" : "Not transcribed"}</b><small>Analysis stays local and project metadata remains reusable.</small></div>
      <div className="advanced-actions"><button onClick={() => void transcribe()}><Captions size={12} /> {document ? "Retranscribe" : "Transcribe locally"}</button><button onClick={() => void analyzeSilence()}><VolumeX size={12} /> Detect silence</button></div>
      {document && <section>{!timed && <p>Retranscribe for audio-aligned word cuts.</p>}<h3><Search size={13} /> Searchable transcript</h3><label className="panel-search"><Search size={13} /><input aria-label="Search transcript" placeholder="Find words…" value={query} onChange={(event) => setQuery(event.target.value)} /></label>
        <div className="transcript-words">{visibleWords.map((word) => <button key={word.id} className={(selected.has(word.id) ? "selected " : "") + (activeSourceUs >= word.startUs && activeSourceUs < word.endUs ? "active" : "")} onClick={() => { toggleWord(word.id); onSeek(timelineTimeForSource(item, word.startUs)); }} title={(word.startUs / SECOND).toFixed(2) + "s"}>{word.text}</button>)}</div>
        <label className="select-label">Filler words<input aria-label="Filler terms" value={fillerText} onChange={(event) => setFillerText(event.target.value)} /></label><div className="advanced-actions"><button onClick={selectFillers}><Sparkles size={12} /> Review fillers</button><button disabled={!timed || !selectedWordIds.length} onClick={applyWordRemoval}><Scissors size={12} /> Remove selected ({selectedWordIds.length})</button></div>
      </section>}
      {asset.kind === "video" && <section>
        <h3>Scene changes</h3>
        <div className="advanced-actions"><button onClick={() => void findScenes()}>Detect scenes</button><button disabled={!sceneCuts.length} onClick={splitScenes}>Split at {sceneCuts.length} cuts</button></div>
        {sceneCuts.length > 0 && <div className="advanced-actions">{sceneCuts.slice(0, 24).map((time) => <button key={time} onClick={() => onSeek(timelineTimeForSource(item, time))}>{(time / SECOND).toFixed(1)}s</button>)}</div>}
      </section>}
      {document && <section>
        <h3>Dialogue highlights</h3>
        <button className="wide-action" onClick={() => {
          const result = suggestDialogueHighlight(words, item.sourceInUs, item.sourceOutUs);
          setHighlight(result);
          if (result) onSeek(timelineTimeForSource(item, result.startUs));
          else onStatus("A highlight needs at least 30 seconds of transcribed source");
        }}>Find a 30–45 second highlight</button>
        {highlight && <><p>{(highlight.startUs / SECOND).toFixed(1)}–{(highlight.endUs / SECOND).toFixed(1)}s in source. Suggested using speech density and filler count.</p><button className="wide-action" onClick={keepHighlight}>Keep suggested excerpt</button></>}
      </section>}
      <details>
        <summary>Local model tools</summary>
        <p>Start a local Qwen or another OpenAI-compatible model that supports JSON responses.</p>
        <label className="select-label">Loopback port<input type="number" min="1024" max="65535" value={modelPort} onChange={(event) => setModelPort(Number(event.target.value))} /></label>
        <label className="select-label">Model name<input value={modelName} onChange={(event) => setModelName(event.target.value)} /></label>
        <label className="select-label">Caption language<select value={translation} onChange={(event) => setTranslation(event.target.value)}>
          <option value="translate-en">English</option><option value="translate-ur">Urdu</option><option value="translate-roman-ur">Roman Urdu</option>
        </select></label>
        <div className="advanced-actions">
          <button disabled={modelBusy || !modelName.trim()} onClick={() => void runLocalText("translate")}>Translate clip captions</button>
          <button disabled={modelBusy || !document || !modelName.trim()} onClick={() => void runLocalText("metadata")}>Draft title, description and chapters</button>
        </div>
        {draft && <label className="select-label">Video publishing draft<textarea rows={8} value={draft} onChange={(event) => setDraft(event.target.value)} /></label>}
      </details>
      <section><h3><VolumeX size={13} /> Silence cleanup</h3><div className="property-grid"><label>Threshold dB<input type="number" min="-80" max="-6" value={thresholdDb} onChange={(event) => setThresholdDb(Number(event.target.value))} /></label><label>Minimum ms<input type="number" min="100" max="30000" value={minimumMs} onChange={(event) => setMinimumMs(Number(event.target.value))} /></label><label>Keep breath ms<input type="number" min="0" max="1000" value={preserveMs} onChange={(event) => setPreserveMs(Number(event.target.value))} /></label><label>Crossfade ms<input type="number" min="0" max="250" value={crossfadeMs} onChange={(event) => setCrossfadeMs(Number(event.target.value))} /></label></div><label className="check-label"><input type="checkbox" checked={ripple} onChange={(event) => setRipple(event.target.checked)} /> Ripple later clips on affected linked tracks</label>
        <button className="wide-action" disabled={!timed} onClick={() => void cutSilenceAndFillers()}>Cut silence and fillers</button>
        {silence && <div className="silence-review">{silence.ranges.map((range, index) => <label key={index}><input type="checkbox" checked={selectedSilences.includes(String(index))} onChange={() => setSelectedSilences((current) => current.includes(String(index)) ? current.filter((value) => value !== String(index)) : [...current, String(index)])} /><span>{(range.startUs / SECOND).toFixed(2)}–{(range.endUs / SECOND).toFixed(2)}s</span><small>{((range.endUs - range.startUs) / SECOND).toFixed(2)}s · peak {range.peakDb.toFixed(1)} dB</small></label>)}</div>}
        {silence && <button className="wide-action" disabled={!selectedSilences.length} onClick={applySilenceRemoval}><Scissors size={13} /> Apply reviewed ranges ({selectedSilences.length})</button>}
      </section>
    </>}
  </div>;
}
function sourceToTimelineRange(item: TimelineItem, startUs: number, endUs: number) { const start = timelineTimeForSource(item, startUs), end = timelineTimeForSource(item, endUs); return { startUs: Math.min(start, end), endUs: Math.max(start, end) }; }
function markRemoved(document: TranscriptDocument, selected: Set<string>): TranscriptDocument { return { ...document, segments: document.segments.map((segment) => ({ ...segment, words: segment.words.map((word: TranscriptWord) => selected.has(word.id) ? { ...word, removed: true } : word) })) }; }
function message(error: unknown) { return error instanceof Error ? error.message : String(error); }
function formatChapterTime(seconds: number) { return new Date(Math.round(seconds) * 1000).toISOString().slice(11, 19); }
