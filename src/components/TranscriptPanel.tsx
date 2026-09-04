import { useEffect, useMemo, useRef, useState } from "react";
import { Captions, Cpu, Search, Scissors, Sparkles, VolumeX } from "lucide-react";
import { detectSilences, pickTranscriptionModel, transcribeLocal, type SilenceAnalysis } from "../lib/native";
import { runBackgroundTask } from "../lib/jobs";
import { parseCaptionFile } from "../lib/captions";
import { id, removeTimelineRanges, SECOND, timelineTimeForSource, touch } from "../lib/project";
import { captionsForTimeline, DEFAULT_FILLER_TERMS, isFillerWord, stableParametersHash, transcriptFromCaptions, transcriptWords } from "../lib/transcript";
import type { AnalysisReference, OpenFrameProject, TimelineItem, TranscriptDocument, TranscriptWord } from "../types/project";

interface Props { project: OpenFrameProject; item?: TimelineItem; playheadUs: number; onProject: (project: OpenFrameProject) => void; onSeek: (timeUs: number) => void; onStatus: (status: string) => void; }

export function TranscriptPanel({ project, item, playheadUs, onProject, onSeek, onStatus }: Props) {
  const projectRef = useRef(project); useEffect(() => { projectRef.current = project; }, [project]);
  const asset = project.assets.find((value) => value.id === item?.assetId);
  const document = project.transcripts.find((value) => value.assetId === asset?.id && (value.itemId === item?.id || !value.itemId));
  const words = transcriptWords(document);
  const [query, setQuery] = useState(""), [fillerText, setFillerText] = useState(DEFAULT_FILLER_TERMS.join(", "));
  const fillerTerms = useMemo(() => fillerText.split(",").map((value) => value.trim()).filter(Boolean), [fillerText]);
  const [selectedWordIds, setSelectedWordIds] = useState<string[]>([]), [silence, setSilence] = useState<SilenceAnalysis>(), [selectedSilences, setSelectedSilences] = useState<string[]>([]);
  const [thresholdDb, setThresholdDb] = useState(-40), [minimumMs, setMinimumMs] = useState(500), [preserveMs, setPreserveMs] = useState(120), [crossfadeMs, setCrossfadeMs] = useState(30), [ripple, setRipple] = useState(true);
  const visibleWords = words.filter((word) => !word.removed && (!query || word.text.toLocaleLowerCase().includes(query.toLocaleLowerCase())));
  const selected = new Set(selectedWordIds);
  const activeSourceUs = item ? item.sourceInUs + Math.max(0, playheadUs - item.startUs) * item.playbackRate : -1;

  async function transcribe() {
    if (!asset || !item) { onStatus("Select an audio or video clip to transcribe"); return; }
    let modelPath = projectRef.current.settings.transcriptionModelPath;
    if (!modelPath) modelPath = await pickTranscriptionModel();
    if (!modelPath) { onStatus("Choose a local transcription model first"); return; }
    onStatus("Transcription queued in the background");
    try {
      const output = await runBackgroundTask({ kind: "transcription", label: "Transcribe " + asset.name, detail: "Running locally with whisper.cpp", dedupeKey: "transcript:" + asset.id + ":" + modelPath,
        run: async ({ signal, report }) => { report(undefined, "Preparing local transcription"); const result = await transcribeLocal(asset.path, modelPath as string); if (signal.aborted) throw new DOMException("Task cancelled", "AbortError"); report(.9, "Building searchable word timings"); return result; } });
      const sourceCaptions = parseCaptionFile(output), transcript = transcriptFromCaptions(asset.id, projectRef.current.sequence.id, item.id, sourceCaptions), timelineCaptions = captionsForTimeline(transcript, item), current = projectRef.current;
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
    if (!item || !document || !selectedWordIds.length) return;
    const picked = words.filter((word) => selected.has(word.id) && !word.removed), ranges = picked.map((word) => sourceToTimelineRange(item, word.startUs, word.endUs)), current = projectRef.current;
    const edited = removeTimelineRanges(current, item.id, ranges, { ripple, crossfadeUs: crossfadeMs * 1000 }), transcripts = edited.transcripts.map((value) => value.id === document.id ? markRemoved(value, selected) : value);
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
  function toggleWord(wordId: string) { setSelectedWordIds((current) => current.includes(wordId) ? current.filter((value) => value !== wordId) : [...current, wordId]); }
  function selectFillers() { setSelectedWordIds(words.filter((word) => !word.removed && isFillerWord(word, fillerTerms)).map((word) => word.id)); }

  return <div className="advanced-panel transcript-panel"><div className="panel-heading"><div><span className="eyebrow">INTELLIGENT EDITING</span><h2>Transcript</h2></div></div>
    {!item || !asset ? <div className="panel-empty"><Captions size={28} /><strong>Select dialogue media</strong><small>Choose an audio or video clip, then transcribe or detect silence.</small></div> : <>
      <div className="model-status"><Cpu size={14} /><span>{asset.name}</span><b>{document ? words.length + " words indexed" : "Not transcribed"}</b><small>Analysis stays local and project metadata remains reusable.</small></div>
      <div className="advanced-actions"><button onClick={() => void transcribe()}><Captions size={12} /> {document ? "Retranscribe" : "Transcribe locally"}</button><button onClick={() => void analyzeSilence()}><VolumeX size={12} /> Detect silence</button></div>
      {document && <section><h3><Search size={13} /> Searchable transcript</h3><label className="panel-search"><Search size={13} /><input aria-label="Search transcript" placeholder="Find words…" value={query} onChange={(event) => setQuery(event.target.value)} /></label>
        <div className="transcript-words">{visibleWords.map((word) => <button key={word.id} className={(selected.has(word.id) ? "selected " : "") + (activeSourceUs >= word.startUs && activeSourceUs < word.endUs ? "active" : "")} onClick={() => { toggleWord(word.id); onSeek(timelineTimeForSource(item, word.startUs)); }} title={(word.startUs / SECOND).toFixed(2) + "s"}>{word.text}</button>)}</div>
        <label className="select-label">Filler words<input aria-label="Filler terms" value={fillerText} onChange={(event) => setFillerText(event.target.value)} /></label><div className="advanced-actions"><button onClick={selectFillers}><Sparkles size={12} /> Review fillers</button><button disabled={!selectedWordIds.length} onClick={applyWordRemoval}><Scissors size={12} /> Remove selected ({selectedWordIds.length})</button></div>
      </section>}
      <section><h3><VolumeX size={13} /> Silence cleanup</h3><div className="property-grid"><label>Threshold dB<input type="number" min="-80" max="-6" value={thresholdDb} onChange={(event) => setThresholdDb(Number(event.target.value))} /></label><label>Minimum ms<input type="number" min="100" max="30000" value={minimumMs} onChange={(event) => setMinimumMs(Number(event.target.value))} /></label><label>Keep breath ms<input type="number" min="0" max="1000" value={preserveMs} onChange={(event) => setPreserveMs(Number(event.target.value))} /></label><label>Crossfade ms<input type="number" min="0" max="250" value={crossfadeMs} onChange={(event) => setCrossfadeMs(Number(event.target.value))} /></label></div><label className="check-label"><input type="checkbox" checked={ripple} onChange={(event) => setRipple(event.target.checked)} /> Ripple later clips on affected linked tracks</label>
        {silence && <div className="silence-review">{silence.ranges.map((range, index) => <label key={index}><input type="checkbox" checked={selectedSilences.includes(String(index))} onChange={() => setSelectedSilences((current) => current.includes(String(index)) ? current.filter((value) => value !== String(index)) : [...current, String(index)])} /><span>{(range.startUs / SECOND).toFixed(2)}–{(range.endUs / SECOND).toFixed(2)}s</span><small>{((range.endUs - range.startUs) / SECOND).toFixed(2)}s · peak {range.peakDb.toFixed(1)} dB</small></label>)}</div>}
        {silence && <button className="wide-action" disabled={!selectedSilences.length} onClick={applySilenceRemoval}><Scissors size={13} /> Apply reviewed ranges ({selectedSilences.length})</button>}
      </section>
    </>}
  </div>;
}
function sourceToTimelineRange(item: TimelineItem, startUs: number, endUs: number) { const start = timelineTimeForSource(item, startUs), end = timelineTimeForSource(item, endUs); return { startUs: Math.min(start, end), endUs: Math.max(start, end) }; }
function markRemoved(document: TranscriptDocument, selected: Set<string>): TranscriptDocument { return { ...document, segments: document.segments.map((segment) => ({ ...segment, words: segment.words.map((word: TranscriptWord) => selected.has(word.id) ? { ...word, removed: true } : word) })) }; }
function message(error: unknown) { return error instanceof Error ? error.message : String(error); }