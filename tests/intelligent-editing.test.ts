import { describe, expect, it } from "vitest";
import { executeEditorAction, searchProject } from "../src/lib/actions";
import { createProject, presets, SECOND } from "../src/lib/project";
import { captionsForTimeline, isFillerWord, transcriptFromCaptions } from "../src/lib/transcript";

describe("structured editor actions and local search", () => {
  it("executes only allow-listed deterministic actions", () => {
    const project = createProject("Actions", presets[0]);
    const result = executeEditorAction({ id: "track.add-audio" }, { project, selectedItemIds: [], playheadUs: 0 });
    expect(result.project?.sequence.tracks.filter((track) => track.kind === "audio")).toHaveLength(3);
    expect(() => executeEditorAction({ id: "system.shell", parameters: { command: "anything" } }, { project, selectedItemIds: [], playheadUs: 0 })).toThrow(/unauthorized/);
  });

  it("finds local assets, clips, captions, markers, and transcript content", () => {
    const project = createProject("Search", presets[0]);
    project.assets.push({ id: "asset", name: "Founder interview.mp4", path: "interview.mp4", kind: "video", durationUs: 10 * SECOND });
    project.sequence.captions.push({ id: "caption", startUs: 0, endUs: SECOND, text: "Build in public", words: [], style: { fontFamily: "Arial", fontSize: 54, fontWeight: 700, color: "#ffffff", strokeColor: "#000000", strokeWidth: 3, backgroundColor: "#000000", backgroundOpacity: .5, shadow: true, alignment: "center", positionY: .8, wordHighlightColor: "#b9f75a", preset: "classic", displayMode: "line", animation: "none", animationDurationUs: 180000, maxLines: 2, maxWordsPerLine: 7, safeMargin: .08 } });
    project.transcripts.push({ id: "doc", assetId: "asset", sequenceId: project.sequence.id, processorId: "test", processorVersion: "1", createdAt: new Date().toISOString(), segments: [{ id: "segment", startUs: 0, endUs: SECOND, words: [{ id: "word", text: "roadmap", startUs: 0, endUs: SECOND }] }] });
    expect(searchProject(project, "founder")[0].kind).toBe("asset");
    expect(searchProject(project, "public")[0].kind).toBe("caption");
    expect(searchProject(project, "roadmap")[0].kind).toBe("transcript");
  });
});

describe("transcript timing and filler review", () => {
  it("creates word timings and maps captions through a trimmed clip", () => {
    const project = createProject("Transcript", presets[0]);
    const track = project.sequence.tracks.find((value) => value.name === "Main video")!;
    const item = { id: "clip", assetId: "asset", trackId: track.id, name: "talk.mp4", kind: "video" as const, startUs: 5 * SECOND, durationUs: 4 * SECOND, sourceInUs: 2 * SECOND, sourceOutUs: 6 * SECOND, volume: 1, opacity: 1, positionX: 0, positionY: 0, scale: 1, rotation: 0, crop: { x: 0, y: 0, width: 1, height: 1 }, flipHorizontal: false, flipVertical: false, brightness: 0, contrast: 1, saturation: 1, fadeInUs: 0, fadeOutUs: 0, playbackRate: 1, reversed: false, blendMode: "normal" as const, mask: { type: "none" as const, x: 0, y: 0, width: 1, height: 1, feather: 0, inverted: false }, keyframes: [], effects: [], transitionIn: { type: "none" as const, durationUs: 0 }, transitionOut: { type: "none" as const, durationUs: 0 }, speedPoints: [], chromaKey: { enabled: false, keyColor: "#00ff00", tolerance: .25, softness: .08, spill: .35, opacity: 1, showMask: false, inverted: false }, autoBackground: { enabled: false, sampledColor: "#00ff00", refinement: .3, temporalSmoothing: .5, mode: "fast-local" as const }, advancedColor: { exposure: 0, vibrance: 0, temperature: 0, tint: 0, highlights: 0, shadows: 0, whites: 0, blacks: 0, fade: 0 }, lutIntensity: 1, stabilization: { enabled: false, strength: .5, smoothing: 15, zoom: 0 }, motionTracking: { regionX: .5, regionY: .5, regionWidth: .2, regionHeight: .2, points: [], analyzed: false }, linkedItemIds: [] };
    const style = project.sequence.captions[0]?.style ?? { fontFamily: "Arial", fontSize: 54, fontWeight: 700, color: "#ffffff", strokeColor: "#000000", strokeWidth: 3, backgroundColor: "#000000", backgroundOpacity: .5, shadow: true, alignment: "center" as const, positionY: .8, wordHighlightColor: "#b9f75a", preset: "classic" as const, displayMode: "line" as const, animation: "none" as const, animationDurationUs: 180000, maxLines: 2 as const, maxWordsPerLine: 7, safeMargin: .08 };
    const document = transcriptFromCaptions("asset", project.sequence.id, item.id, [{ id: "source", startUs: 2 * SECOND, endUs: 4 * SECOND, text: "um hello", words: [], style }]);
    const captions = captionsForTimeline(document, item);
    expect(captions[0]).toMatchObject({ startUs: 5 * SECOND, endUs: 7 * SECOND, text: "um hello" });
    expect(isFillerWord(document.segments[0].words[0], ["um", "uh"])).toBe(true);
  });
});