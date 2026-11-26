import { useEffect, useRef, useState } from "react";
import { Captions, Cpu, Download, Gauge, Palette, ScanSearch, Scissors, Upload, WandSparkles } from "lucide-react";
import { analyzeMotion, detectMediaCapabilities, generateProxy, pickLutFile, pickTranscriptionModel, sampleClipTone, transcribeLocal, type MediaCapabilities } from "../lib/native";
import { parseCaptionFile, serializeSrt, serializeVtt } from "../lib/captions";
import { defaultCaptionStyle, formatTime, id, keyframeAt, SECOND, timelineTimeForSource, touch } from "../lib/project";
import { runBackgroundTask } from "../lib/jobs";
import type { Caption, OpenFrameProject, SpeedPoint, TimelineItem } from "../types/project";
import { TranscriptPanel } from "./TranscriptPanel";

export function AdvancedToolPanel({ tool, project, item, playheadUs, onProject, onItem, onSeek, onStatus }: { tool: string; project: OpenFrameProject; item?: TimelineItem; playheadUs: number; onProject: (project: OpenFrameProject) => void; onItem: (item: TimelineItem) => void; onSeek: (timeUs: number) => void; onStatus: (status: string) => void }) {
  if (tool === "captions") return <CaptionPanel project={project} item={item} playheadUs={playheadUs} onProject={onProject} onStatus={onStatus} />;
  if (tool === "transcript") return <TranscriptPanel project={project} item={item} playheadUs={playheadUs} onProject={onProject} onSeek={onSeek} onStatus={onStatus} />;
  if (!item) return <div className="panel-empty advanced-empty"><ScanSearch size={30} /><strong>Select a video clip</strong><small>Advanced cutout, tracking, speed, color, and proxy controls are clip-specific.</small></div>;
  return tool === "cutout" ? <CutoutPanel item={item} onItem={onItem} /> : <PerformancePanel project={project} item={item} playheadUs={playheadUs} onProject={onProject} onItem={onItem} onStatus={onStatus} />;
}

function CaptionPanel({ project, item, playheadUs, onProject, onStatus }: { project: OpenFrameProject; item?: TimelineItem; playheadUs: number; onProject: (project: OpenFrameProject) => void; onStatus: (status: string) => void }) {
  const input = useRef<HTMLInputElement>(null);
  const update = (captions: Caption[]) => onProject({ ...project, sequence: { ...project.sequence, captions } });
  const add = () => update([...project.sequence.captions, { id: id("caption"), startUs: playheadUs, endUs: playheadUs + 2 * SECOND, text: "New caption", words: [], style: defaultCaptionStyle() }]);
  const importFile = async (file?: File) => { if (!file) return; const captions = parseCaptionFile(await file.text()); update([...project.sequence.captions, ...captions]); onStatus(`Imported ${captions.length} captions`); };
  const download = (format: "srt" | "vtt") => { const content = format === "srt" ? serializeSrt(project.sequence.captions) : serializeVtt(project.sequence.captions); const url = URL.createObjectURL(new Blob([content], { type: "text/plain" })); const anchor = document.createElement("a"); anchor.href = url; anchor.download = `${project.name}.${format}`; anchor.click(); URL.revokeObjectURL(url); };
  const asset = project.assets.find((value) => value.id === item?.assetId);
  const chooseModel = async () => { const transcriptionModelPath = await pickTranscriptionModel(); if (transcriptionModelPath) onProject({ ...project, settings: { ...project.settings, transcriptionModelPath } }); };
  const [language, setLanguage] = useState("auto");
  const [translate, setTranslate] = useState(false);
  const transcribe = async () => { if (!asset) { onStatus("Select a video or audio clip to transcribe"); return; } let transcriptionModelPath = project.settings.transcriptionModelPath; if (!transcriptionModelPath) transcriptionModelPath = await pickTranscriptionModel(); if (!transcriptionModelPath) return; onStatus("Transcribing locally…"); try { const captions = parseCaptionFile(await transcribeLocal(asset.path, transcriptionModelPath, language, translate)); onProject({ ...project, settings: { ...project.settings, transcriptionModelPath }, sequence: { ...project.sequence, captions: [...project.sequence.captions, ...captions] } }); onStatus("Local transcription added " + captions.length + " captions"); } catch (error) { onStatus("Local transcription failed: " + error); } };  return <div className="advanced-panel"><div className="panel-heading"><div><span className="eyebrow">TEXT ENGINE</span><h2>Captions</h2></div></div><div className="advanced-actions"><button onClick={add}>+ Manual</button><button onClick={() => input.current?.click()}><Upload size={12} /> Import</button><button onClick={() => download("srt")}><Download size={12} /> SRT</button><button onClick={() => download("vtt")}><Download size={12} /> VTT</button></div><input ref={input} hidden type="file" accept=".srt,.vtt,text/plain" onChange={(event) => void importFile(event.target.files?.[0])} />
    <div className="advanced-actions">
      <button disabled={!project.sequence.captions.some((caption) => caption.words.length)} onClick={() => update(project.sequence.captions.map((caption) => caption.words.length ? {
        ...caption, style: { ...caption.style, preset: "bold", displayMode: "word", animation: "pop", animationDurationUs: 100_000, fontSize: 76, strokeWidth: 5, wordHighlightColor: "#ffe154", backgroundOpacity: 0 }
      } : caption))}>Punch words</button>
      <button disabled={!project.sequence.captions.some((caption) => caption.words.length)} onClick={() => update(project.sequence.captions.map((caption) => caption.words.length ? {
        ...caption, style: { ...caption.style, preset: "boxed", displayMode: "word", animation: "slide-up", animationDurationUs: 100_000, fontSize: 60, wordHighlightColor: "#ffffff", backgroundOpacity: .72 }
      } : caption))}>Slide words</button>
    </div>
    <div className="caption-list">{project.sequence.captions.map((caption) => <article key={caption.id} className="caption-card"><textarea aria-label="Caption text" value={caption.text} onChange={(event) => update(project.sequence.captions.map((value) => value.id === caption.id ? { ...value, text: event.target.value } : value))} /><div className="property-grid"><label>Start (s)<input aria-label="Caption start" type="number" step=".1" value={(caption.startUs / SECOND).toFixed(1)} onChange={(event) => update(project.sequence.captions.map((value) => value.id === caption.id ? { ...value, startUs: Math.round(Number(event.target.value) * SECOND) } : value))} /></label><label>End (s)<input aria-label="Caption end" type="number" step=".1" value={(caption.endUs / SECOND).toFixed(1)} onChange={(event) => update(project.sequence.captions.map((value) => value.id === caption.id ? { ...value, endUs: Math.round(Number(event.target.value) * SECOND) } : value))} /></label></div><div className="caption-style-row"><input aria-label="Caption color" type="color" value={caption.style.color} onChange={(event) => updateStyle(project, caption.id, { color: event.target.value }, update)} /><input aria-label="Caption background" type="color" value={caption.style.backgroundColor} onChange={(event) => updateStyle(project, caption.id, { backgroundColor: event.target.value }, update)} /><input aria-label="Caption size" type="number" min="8" max="300" value={caption.style.fontSize} onChange={(event) => updateStyle(project, caption.id, { fontSize: Number(event.target.value) }, update)} /><button aria-label="Delete caption" onClick={() => update(project.sequence.captions.filter((value) => value.id !== caption.id))}>×</button></div><div className="caption-animation-row"><select aria-label="Caption preset" value={caption.style.preset} onChange={(event) => { const preset = event.target.value as Caption["style"]["preset"]; updateStyle(project, caption.id, { preset, ...captionPreset(preset) }, update); }}><option value="classic">Classic</option><option value="bold">Bold</option><option value="minimal">Minimal</option><option value="boxed">Boxed</option></select><select aria-label="Caption display mode" value={caption.style.displayMode} onChange={(event) => updateStyle(project, caption.id, { displayMode: event.target.value as Caption["style"]["displayMode"] }, update)}><option value="line">Full line</option><option value="phrase">Active word highlight</option><option value="word">One word</option></select><select aria-label="Caption animation" value={caption.style.animation} onChange={(event) => updateStyle(project, caption.id, { animation: event.target.value as Caption["style"]["animation"] }, update)}><option value="none">No animation</option><option value="pop">Pop</option><option value="fade">Fade</option><option value="slide-up">Slide up</option></select><input aria-label="Caption highlight color" title="Active word color" type="color" value={caption.style.wordHighlightColor} onChange={(event) => updateStyle(project, caption.id, { wordHighlightColor: event.target.value }, update)} /></div></article>)}</div>
    <div className="model-status"><Cpu size={14} /><span>Local transcription adapter</span><b>{project.settings.transcriptionModelPath ? "Model configured" : "Model not installed"}</b><small>Runs entirely on-device with a compatible whisper.cpp model and CLI placed together.</small></div>
    <label className="select-label">Spoken language<select value={language} onChange={(event) => setLanguage(event.target.value)}><option value="auto">Auto detect</option>{["en", "es", "fr", "de", "pt", "hi", "ur", "ar", "ja", "ko", "zh"].map((code) => <option key={code} value={code}>{new Intl.DisplayNames(["en"], { type: "language" }).of(code)}</option>)}</select></label>
    <label className="check-label"><input type="checkbox" checked={translate} onChange={(event) => setTranslate(event.target.checked)} /> Translate to English</label>
    <div className="advanced-actions"><button onClick={() => void chooseModel()}><Cpu size={12} /> Choose model</button><button disabled={!asset} onClick={() => void transcribe()}><Captions size={12} /> Auto captions</button></div>
  </div>;
}

function CutoutPanel({ item, onItem }: { item: TimelineItem; onItem: (item: TimelineItem) => void }) {
  const chroma = item.chromaKey, auto = item.autoBackground;
  return <div className="advanced-panel"><div className="panel-heading"><div><span className="eyebrow">LOCAL CUTOUT</span><h2>Background</h2></div></div><section><h3><WandSparkles size={14} /> Chroma key</h3><label className="check-label"><input aria-label="Enable chroma key" type="checkbox" checked={chroma.enabled} onChange={(event) => onItem({ ...item, chromaKey: { ...chroma, enabled: event.target.checked } })} /> Enable green-screen removal</label><label className="color-label">Key color<input aria-label="Key color" type="color" value={chroma.keyColor} onChange={(event) => onItem({ ...item, chromaKey: { ...chroma, keyColor: event.target.value } })} /></label>{(["tolerance", "softness", "spill", "opacity"] as const).map((key) => <label className="slider-label" key={key}><span>{key} <b>{Math.round(chroma[key] * 100)}%</b></span><input aria-label={`Chroma ${key}`} type="range" min="0" max="1" step=".01" value={chroma[key]} onChange={(event) => onItem({ ...item, chromaKey: { ...chroma, [key]: Number(event.target.value) } })} /></label>)}<label className="check-label"><input aria-label="Show chroma mask" type="checkbox" checked={chroma.showMask} onChange={(event) => onItem({ ...item, chromaKey: { ...chroma, showMask: event.target.checked } })} /> Show mask</label><label className="check-label"><input aria-label="Invert chroma key" type="checkbox" checked={chroma.inverted} onChange={(event) => onItem({ ...item, chromaKey: { ...chroma, inverted: event.target.checked } })} /> Invert</label></section>
    <section><h3>Automatic background removal</h3><label className="check-label"><input aria-label="Enable automatic background removal" type="checkbox" checked={auto.enabled} onChange={(event) => onItem({ ...item, autoBackground: { ...auto, enabled: event.target.checked } })} /> Fast local sampled-color cutout</label><label className="color-label">Background sample<input aria-label="Background sample" type="color" value={auto.sampledColor} onChange={(event) => onItem({ ...item, autoBackground: { ...auto, sampledColor: event.target.value } })} /></label><label className="slider-label"><span>Refinement <b>{Math.round(auto.refinement * 100)}%</b></span><input aria-label="Background refinement" type="range" min="0" max="1" step=".01" value={auto.refinement} onChange={(event) => onItem({ ...item, autoBackground: { ...auto, refinement: Number(event.target.value) } })} /></label><div className="model-status"><Cpu size={14} /><span>Semantic person segmentation</span><b>Optional model not installed</b><small>The fast local mode is available now. Semantic background removal remains disabled until a compatible licensed local model is configured.</small></div></section>
  </div>;
}

function PerformancePanel({ project, item, playheadUs, onProject, onItem, onStatus }: { project: OpenFrameProject; item: TimelineItem; playheadUs: number; onProject: (project: OpenFrameProject) => void; onItem: (item: TimelineItem) => void; onStatus: (status: string) => void }) {
  const [capabilities, setCapabilities] = useState<MediaCapabilities>(); useEffect(() => { void detectMediaCapabilities().then(setCapabilities); }, []);
  const asset = project.assets.find((value) => value.id === item.assetId); const localUs = Math.max(0, Math.min(item.durationUs, playheadUs - item.startUs));
  const addSpeed = () => { const point: SpeedPoint = { id: id("speed"), timeUs: localUs, rate: item.playbackRate, easing: "ease-in-out" }; onItem({ ...item, speedPoints: [...item.speedPoints.filter((value) => Math.abs(value.timeUs - localUs) > 10_000), point].sort((a, b) => a.timeUs - b.timeUs) }); };
  const runProxy = async () => {
    if (!asset) return; onStatus("Proxy generation queued");
    try {
      const proxy = await runBackgroundTask({ kind: "proxy", label: "Generate proxy · " + asset.name, detail: String(project.settings.proxyResolution) + "px · " + project.settings.proxyQuality, dedupeKey: "proxy:" + asset.id + ":" + project.settings.proxyResolution + ":" + project.settings.proxyQuality,
        run: async ({ signal, report }) => { report(undefined, "Encoding local edit proxy"); const value = await generateProxy(asset.path, project.settings.proxyResolution, project.settings.proxyQuality); if (signal.aborted) throw new DOMException("Task cancelled", "AbortError"); return value; } });
      onProject(touch({ ...project, assets: project.assets.map((value) => value.id === asset.id ? { ...value, proxyPath: proxy.path, proxyEnabled: true, proxyStatus: "ready", proxyResolution: proxy.resolution, proxyQuality: proxy.quality, proxySourceFingerprint: proxy.sourceFingerprint } : value) }));
      onStatus("Proxy ready · exports still use the source file");
    } catch (error) { if (!(error instanceof DOMException && error.name === "AbortError")) onStatus("Proxy failed: " + error); }
  };
  const [referenceId, setReferenceId] = useState("");
  const [look, setLook] = useState<{ clipId: string; brightness: number; contrast: number; saturation: number }>();
  const references = project.sequence.tracks.flatMap((track) => track.items).filter((clip) => clip.id !== item.id && clip.kind === "video");
  useEffect(() => { setLook(undefined); setReferenceId(""); }, [item.id]);

  async function suggestLook() {
    if (asset?.kind !== "video") return;
    try {
      const proposal = await runBackgroundTask({
        kind: "analysis", label: referenceId ? "Sample clips for color match" : "Sample clip for an auto look",
        run: async ({ signal }) => {
          const current = await sampleClipTone(asset.path, item.sourceInUs, item.sourceOutUs - item.sourceInUs);
          signal.throwIfAborted();
          const reference = references.find((clip) => clip.id === referenceId);
          const source = project.assets.find((entry) => entry.id === reference?.assetId);
          const target = reference && source
            ? await sampleClipTone(source.path, reference.sourceInUs, reference.sourceOutUs - reference.sourceInUs)
            : { luma: 122, contrastSpan: 140, saturation: 31 };
          const bound = (value: number, low: number, high: number) => Math.max(low, Math.min(high, value));
          return {
            clipId: item.id,
            brightness: bound((target.luma - current.luma) / 219, -.28, .28),
            contrast: bound(target.contrastSpan / current.contrastSpan, .75, 1.35),
            saturation: bound(target.saturation / Math.max(5, current.saturation), .65, 1.5),
          };
        },
      });
      setLook(proposal);
      onStatus("Color suggestion ready. Review and apply it below.");
    } catch (error) { onStatus("Color sampling failed: " + error); }
  }

  function reframeVertically() {
    if (!asset?.width || !asset.height || item.rotation || item.crop.width !== 1 || item.crop.height !== 1 || item.keyframes.length) {
      onStatus("Select an uncropped video clip without transform keyframes for automatic reframing");
      return;
    }
    if (project.sequence.tracks.some((track) => track.locked && track.items.some((clip) => clip.id === item.id))) return;
    const width = 1080, height = 1920;
    const cover = Math.max(width / asset.width, height / asset.height);
    const fit = Math.min(width / asset.width, height / asset.height);
    if (cover / fit > 4) { onStatus("This aspect ratio needs more zoom than the editor supports"); return; }
    const visiblePoints = item.motionTracking.points.filter((point) => point.confidence >= .3 && point.timeUs >= 0 && point.timeUs <= item.durationUs);
    const stride = Math.max(1, Math.ceil(visiblePoints.length / 48));
    const keyframes = visiblePoints.filter((_, index) => index % stride === 0).map((point) => {
      const position = item.startUs + point.timeUs;
      const frame = keyframeAt(item, position);
      const maxX = Math.max(0, (asset.width! * cover - width) / 2);
      const maxY = Math.max(0, (asset.height! * cover - height) / 2);
      return { ...frame, id: id("keyframe"), easing: "linear" as const, scale: cover / fit,
        positionX: Math.max(-maxX, Math.min(maxX, (.5 - point.x) * asset.width! * cover)),
        positionY: Math.max(-maxY, Math.min(maxY, (.5 - point.y) * asset.height! * cover)),
      };
    }).sort((a, b) => a.timeUs - b.timeUs);
    const updated = { ...item, scale: cover / fit, positionX: 0, positionY: 0, keyframes,
      motionTracking: { ...item.motionTracking, analyzed: false } };
    onProject(touch({ ...project, sequence: { ...project.sequence, width, height,
      tracks: project.sequence.tracks.map((track) => ({ ...track, items: track.items.map((clip) => clip.id === item.id ? updated : clip) })),
    } }));
    onStatus(keyframes.length ? "Reframed to 9:16 using the tracked detail" : "Reframed to 9:16 with a center crop");
  }

  const runTracking = async () => {
    if (!asset) return; onStatus("Motion analysis queued");
    try {
      const points = await runBackgroundTask({ kind: "analysis", label: "Track motion · " + asset.name, detail: "Reusable forward tracking data", dedupeKey: "motion:" + asset.id,
        run: async ({ signal, report }) => { report(undefined, "Analyzing motion locally"); const value = await analyzeMotion(asset.path); if (signal.aborted) throw new DOMException("Task cancelled", "AbortError"); return value; } });
      const tracking = { id: id("tracking"), assetId: asset.id, name: item.name + " forward track", regionX: item.motionTracking.regionX, regionY: item.motionTracking.regionY, regionWidth: item.motionTracking.regionWidth, regionHeight: item.motionTracking.regionHeight, points, processorId: "local-template-tracker", processorVersion: "2", createdAt: new Date().toISOString() };
      const clipPoints = points.filter((point) => point.timeUs >= item.sourceInUs && point.timeUs <= item.sourceOutUs)
        .map((point) => ({ ...point, timeUs: timelineTimeForSource(item, point.timeUs) - item.startUs }))
        .sort((a, b) => a.timeUs - b.timeUs);
      const updated = { ...item, motionTracking: { ...item.motionTracking, points: clipPoints, analyzed: true } };
      onProject(touch({ ...project, trackingData: [...project.trackingData, tracking], sequence: { ...project.sequence, tracks: project.sequence.tracks.map((track) => ({ ...track, items: track.items.map((value) => value.id === item.id ? updated : value) })) } }));
      onStatus("Motion analysis created " + points.length + " reusable points");
    } catch (error) { if (!(error instanceof DOMException && error.name === "AbortError")) onStatus("Motion analysis failed: " + error); }
  };
  return <div className="advanced-panel"><div className="panel-heading"><div><span className="eyebrow">ADVANCED VIDEO</span><h2>Performance</h2></div></div><section><h3><Gauge size={14} /> Speed ramp</h3><button className="wide-action" onClick={addSpeed}>Add speed point at {formatTime(localUs)}</button>{item.speedPoints.map((point) => <div className="speed-row" key={point.id}><code>{formatTime(point.timeUs)}</code><input aria-label="Speed point rate" type="number" min=".25" max="4" step=".05" value={point.rate} onChange={(event) => onItem({ ...item, speedPoints: item.speedPoints.map((value) => value.id === point.id ? { ...value, rate: Number(event.target.value) } : value) })} /><select value={point.easing} onChange={(event) => onItem({ ...item, speedPoints: item.speedPoints.map((value) => value.id === point.id ? { ...value, easing: event.target.value as SpeedPoint["easing"] } : value) })}><option value="linear">Linear</option><option value="ease-in">Ease in</option><option value="ease-out">Ease out</option><option value="ease-in-out">Ease both</option></select><button onClick={() => onItem({ ...item, speedPoints: item.speedPoints.filter((value) => value.id !== point.id) })}>×</button></div>)}</section>
    {asset?.kind === "video" && <section><h3>Color match and auto look</h3>
      <label className="select-label">Reference clip<select value={referenceId} onChange={(event) => { setReferenceId(event.target.value); setLook(undefined); }}>
        <option value="">Auto look</option>
        {references.map((clip) => <option key={clip.id} value={clip.id}>{clip.name}</option>)}
      </select></label>
      <button className="wide-action" disabled={item.keyframes.length > 0} onClick={() => void suggestLook()}>Suggest match</button>
      {!!item.keyframes.length && <small>Preserve existing color keyframes by choosing a clip without keyframes.</small>}
      {look?.clipId === item.id && <><small>Brightness {look.brightness.toFixed(2)} · Contrast {look.contrast.toFixed(2)} · Saturation {look.saturation.toFixed(2)}</small>
        <button className="wide-action" onClick={() => onItem({ ...item, brightness: look.brightness, contrast: look.contrast, saturation: look.saturation })}>Apply color settings</button></>}
    </section>}
    <section><h3>Export treatments</h3>
      <label className="check-label"><input type="checkbox" checked={!!item.restoreVideo} onChange={(event) => onItem({ ...item, restoreVideo: event.target.checked })} /> Denoise and use Lanczos scaling</label>
      <label className="check-label"><input type="checkbox" checked={!!item.interpolateMotion} onChange={(event) => onItem({ ...item, interpolateMotion: event.target.checked })} /> Interpolate frames for slowed clips</label>
      {asset?.kind === "video" && <button className="wide-action" onClick={reframeVertically}>Reframe sequence to 9:16</button>}
      <small>Reframing follows an analyzed detail when available. Otherwise it centers the crop.</small>
    </section>
    <section><h3><Palette size={14} /> Advanced color</h3>{(["exposure", "vibrance", "temperature", "tint", "highlights", "shadows", "whites", "blacks", "fade"] as const).map((key) => <label className="slider-label" key={key}><span>{key} <b>{item.advancedColor[key].toFixed(2)}</b></span><input aria-label={`Advanced ${key}`} type="range" min={key === "exposure" ? -5 : -1} max={key === "exposure" ? 5 : 1} step=".01" value={item.advancedColor[key]} onChange={(event) => onItem({ ...item, advancedColor: { ...item.advancedColor, [key]: Number(event.target.value) } })} /></label>)}<div className="lut-row"><button onClick={async () => { const lutPath = await pickLutFile(); if (lutPath) onItem({ ...item, lutPath }); }}>Choose LUT</button><span title={item.lutPath}>{item.lutPath?.split(/[\\/]/).at(-1) ?? "None"}</span><input aria-label="LUT intensity" type="range" min="0" max="1" step=".01" value={item.lutIntensity} onChange={(event) => onItem({ ...item, lutIntensity: Number(event.target.value) })} /></div></section>
    <section><h3>Stabilization & tracking</h3><label className="check-label"><input aria-label="Enable stabilization" type="checkbox" checked={item.stabilization.enabled} onChange={(event) => onItem({ ...item, stabilization: { ...item.stabilization, enabled: event.target.checked } })} /> Stabilize locally</label><label className="slider-label"><span>Strength <b>{Math.round(item.stabilization.strength * 100)}%</b></span><input aria-label="Stabilization strength" type="range" min="0" max="1" step=".01" value={item.stabilization.strength} onChange={(event) => onItem({ ...item, stabilization: { ...item.stabilization, strength: Number(event.target.value) } })} /></label><button className="wide-action" onClick={() => void runTracking()}><ScanSearch size={13} /> Analyze motion forward</button>{item.motionTracking.analyzed && <small>{item.motionTracking.points.length} tracking points cached in the project.</small>}</section>
    <section><h3>Proxy & acceleration</h3><button className="wide-action" onClick={() => void runProxy()}><Scissors size={13} /> {asset?.proxyStatus === "ready" ? "Regenerate proxy" : "Generate " + project.settings.proxyResolution + "px proxy"}</button>{asset?.proxyStatus === "ready" && <label className="check-label"><input aria-label="Use proxy" type="checkbox" checked={asset.proxyEnabled} onChange={(event) => onProject({ ...project, assets: project.assets.map((value) => value.id === asset.id ? { ...value, proxyEnabled: event.target.checked } : value) })} /> Use proxy for preview</label>}<label className="select-label">Proxy mode<select aria-label="Proxy mode" value={project.settings.proxyMode} onChange={(event) => { const proxyMode = event.target.value as OpenFrameProject["settings"]["proxyMode"]; onProject({ ...project, settings: { ...project.settings, proxyMode }, assets: proxyMode === "off" ? project.assets.map((value) => ({ ...value, proxyEnabled: false })) : project.assets }); }}><option value="off">Off</option><option value="manual">Manual</option><option value="automatic">Automatic</option></select></label><label className="select-label">Proxy resolution<select aria-label="Proxy resolution" value={project.settings.proxyResolution} onChange={(event) => onProject({ ...project, settings: { ...project.settings, proxyResolution: Number(event.target.value) as OpenFrameProject["settings"]["proxyResolution"] } })}><option value="540">540px</option><option value="720">720px</option><option value="960">960px</option></select></label><label className="select-label">Proxy quality<select aria-label="Proxy quality" value={project.settings.proxyQuality} onChange={(event) => onProject({ ...project, settings: { ...project.settings, proxyQuality: event.target.value as OpenFrameProject["settings"]["proxyQuality"] } })}><option value="small">Small files</option><option value="balanced">Balanced</option><option value="high">High</option></select></label><label className="select-label">Preview quality<select aria-label="Preview quality" value={project.settings.previewQuality} onChange={(event) => onProject({ ...project, settings: { ...project.settings, previewQuality: event.target.value as OpenFrameProject["settings"]["previewQuality"] } })}><option value="full">Full</option><option value="half">1/2</option><option value="quarter">1/4</option><option value="proxy">Proxy</option></select></label><label className="select-label">Export encoder<select aria-label="Hardware encoder" value={project.settings.hardwareEncoder} onChange={(event) => onProject({ ...project, settings: { ...project.settings, hardwareEncoder: event.target.value as OpenFrameProject["settings"]["hardwareEncoder"] } })}><option value="software">Software H.264</option>{capabilities?.hardwareEncoders.map((encoder) => <option key={encoder} value={encoder}>{encoder}</option>)}</select></label><small>{capabilities ? `${capabilities.filters.length} advanced filters · ${capabilities.hardwareEncoders.length} hardware backends detected` : "Detecting local capabilities…"}</small></section>
  </div>;
}
function updateStyle(project: OpenFrameProject, id: string, patch: Partial<Caption["style"]>, update: (captions: Caption[]) => void) { update(project.sequence.captions.map((caption) => caption.id === id ? { ...caption, style: { ...caption.style, ...patch } } : caption)); }
function captionPreset(preset: Caption["style"]["preset"]): Partial<Caption["style"]> { if (preset === "bold") return { fontSize: 72, fontWeight: 800, strokeWidth: 4, backgroundOpacity: .15 }; if (preset === "minimal") return { fontSize: 48, fontWeight: 600, strokeWidth: 0, backgroundOpacity: 0, shadow: false }; if (preset === "boxed") return { fontSize: 56, fontWeight: 700, strokeWidth: 0, backgroundOpacity: .78, shadow: true }; return { fontSize: 54, fontWeight: 700, strokeWidth: 3, backgroundOpacity: .55, shadow: true }; }
