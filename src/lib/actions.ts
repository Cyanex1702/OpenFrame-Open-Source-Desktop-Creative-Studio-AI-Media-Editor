import { addSequence, addTrack, createCompoundClip, duplicateActiveSequence, id, rippleDeleteItems, splitItem, touch } from "./project";
import type { OpenFrameProject, TimelineItem, TrackKind } from "../types/project";

export interface ActionRequest { id: string; parameters?: Record<string, string | number | boolean>; }
export interface ActionResult { project?: OpenFrameProject; selectedItemIds?: string[]; message: string; panel?: "media" | "captions" | "transcript" | "cutout" | "advanced"; }
export interface EditorActionContext { project: OpenFrameProject; selectedItemIds: string[]; playheadUs: number; }
export interface EditorActionDefinition { id: string; title: string; group: string; keywords: string[]; shortcut?: string; }

export const editorActions: EditorActionDefinition[] = [
  { id: "panel.transcript", title: "Open transcript editor", group: "Intelligent editing", keywords: ["text", "speech", "filler", "silence"], shortcut: "Ctrl+K" },
  { id: "panel.captions", title: "Open captions editor", group: "Intelligent editing", keywords: ["subtitle", "animated", "text"] },
  { id: "timeline.split", title: "Split selected linked clips at playhead", group: "Timeline", keywords: ["cut", "razor"], shortcut: "S" },
  { id: "timeline.ripple-delete", title: "Ripple delete selected clips", group: "Timeline", keywords: ["remove", "close gap"] },
  { id: "timeline.compound", title: "Create compound clip from selection", group: "Timeline", keywords: ["nest", "group"] },
  { id: "timeline.add-marker", title: "Add marker at playhead", group: "Timeline", keywords: ["note", "cue"] },
  { id: "track.add-video", title: "Add video overlay track", group: "Tracks", keywords: ["layer", "overlay"] },
  { id: "track.add-audio", title: "Add audio track", group: "Tracks", keywords: ["music", "voice"] },
  { id: "track.add-graphic", title: "Add image overlay track", group: "Tracks", keywords: ["image", "layer"] },
  { id: "sequence.add", title: "Create sequence", group: "Sequences", keywords: ["timeline", "new"] },
  { id: "sequence.duplicate", title: "Duplicate active sequence", group: "Sequences", keywords: ["copy"] },
];

const allowed = new Set(editorActions.map((action) => action.id));

export function executeEditorAction(request: ActionRequest, context: EditorActionContext): ActionResult {
  if (!allowed.has(request.id)) throw new Error("Unknown or unauthorized editor action: " + request.id);
  const { project, selectedItemIds, playheadUs } = context;
  switch (request.id) {
    case "panel.transcript": return { message: "Transcript editor opened", panel: "transcript" };
    case "panel.captions": return { message: "Captions editor opened", panel: "captions" };
    case "track.add-video": return trackResult(addTrack(project, "video"), "video");
    case "track.add-audio": return trackResult(addTrack(project, "audio"), "audio");
    case "track.add-graphic": return trackResult(addTrack(project, "graphic"), "graphic");
    case "sequence.add": return { project: addSequence(project), selectedItemIds: [], message: "New sequence created" };
    case "sequence.duplicate": return { project: duplicateActiveSequence(project), selectedItemIds: [], message: "Sequence duplicated" };
    case "timeline.add-marker": {
      const label = String(request.parameters?.label ?? "Marker").trim().slice(0, 80) || "Marker";
      const marker = { id: id("marker"), timeUs: Math.max(0, playheadUs), label, color: "#b9f75a", kind: "manual" as const };
      return { project: touch({ ...project, sequence: { ...project.sequence, markers: [...project.sequence.markers, marker].sort((left, right) => left.timeUs - right.timeUs) } }), message: "Marker added" };
    }
    case "timeline.split": {
      if (!selectedItemIds.length) return { message: "Select a clip to split" };
      let next = project;
      for (const itemId of selectedItemIds) next = splitItem(next, itemId, playheadUs);
      return { project: next, selectedItemIds, message: "Selected clips split" };
    }
    case "timeline.ripple-delete":
      return selectedItemIds.length ? { project: rippleDeleteItems(project, selectedItemIds), selectedItemIds: [], message: "Selection ripple deleted" } : { message: "Select clips to ripple delete" };
    case "timeline.compound": {
      if (!selectedItemIds.length) return { message: "Select clips to create a compound" };
      const result = createCompoundClip(project, selectedItemIds);
      return result.item ? { project: result.project, selectedItemIds: [result.item.id], message: "Compound clip created" } : { message: "The selection could not be compounded" };
    }
  }
  return { message: "Action completed" };
}

function trackResult(project: OpenFrameProject, kind: Exclude<TrackKind, "text">): ActionResult {
  return { project, message: (kind === "graphic" ? "Image overlay" : kind[0].toUpperCase() + kind.slice(1)) + " track added" };
}

export type ProjectSearchKind = "asset" | "clip" | "caption" | "transcript" | "marker";
export interface ProjectSearchResult { id: string; kind: ProjectSearchKind; title: string; detail: string; timeUs?: number; itemId?: string; assetId?: string; }

export function searchProject(project: OpenFrameProject, query: string): ProjectSearchResult[] {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return [];
  const matches = (value: string) => value.toLocaleLowerCase().includes(needle);
  const results: ProjectSearchResult[] = [];
  for (const asset of project.assets) if (matches(asset.name)) results.push({ id: "asset:" + asset.id, kind: "asset", title: asset.name, detail: "Project media · " + asset.kind, assetId: asset.id });
  for (const track of project.sequence.tracks) for (const item of track.items) if (matches(item.name)) results.push({ id: "clip:" + item.id, kind: "clip", title: item.name, detail: track.name, itemId: item.id, assetId: item.assetId, timeUs: item.startUs });
  for (const caption of project.sequence.captions) if (matches(caption.text)) results.push({ id: "caption:" + caption.id, kind: "caption", title: caption.text, detail: "Caption", timeUs: caption.startUs });
  for (const marker of project.sequence.markers) if (matches(marker.label)) results.push({ id: "marker:" + marker.id, kind: "marker", title: marker.label, detail: "Timeline marker", timeUs: marker.timeUs });
  for (const document of project.transcripts.filter((value) => value.sequenceId === project.sequence.id)) {
    for (const segment of document.segments) {
      const text = segment.words.filter((word) => !word.removed).map((word) => word.text).join(" ");
      if (matches(text)) results.push({ id: "transcript:" + segment.id, kind: "transcript", title: text, detail: "Transcript · " + (project.assets.find((asset) => asset.id === document.assetId)?.name ?? "media"), itemId: document.itemId, assetId: document.assetId, timeUs: project.sequence.tracks.flatMap((track) => track.items).find((item) => item.id === document.itemId)?.startUs });
    }
  }
  return results.slice(0, 40);
}

export function locateTimelineItem(project: OpenFrameProject, itemId?: string): TimelineItem | undefined {
  return itemId ? project.sequence.tracks.flatMap((track) => track.items).find((item) => item.id === itemId) : undefined;
}