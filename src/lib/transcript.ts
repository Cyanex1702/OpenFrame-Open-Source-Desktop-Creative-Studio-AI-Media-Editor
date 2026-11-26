import type { Caption, TranscriptDocument, TranscriptWord, TimelineItem } from "../types/project";
import { defaultCaptionStyle, id, timelineTimeForSource } from "./project";

export const DEFAULT_FILLER_TERMS = ["um", "uh", "erm", "hmm", "like", "you know", "sort of", "kind of"];

export function transcriptFromCaptions(assetId: string, sequenceId: string, itemId: string | undefined, captions: Caption[], processorId = "whisper-local", processorVersion = "1"): TranscriptDocument {
  return {
    id: id("transcript"), assetId, sequenceId, itemId, processorId, processorVersion, createdAt: new Date().toISOString(),
    segments: captions.map((caption) => {
      const raw = caption.words.length ? caption.words : distributeWords(caption.text, caption.startUs, caption.endUs);
      return { id: id("segment"), startUs: caption.startUs, endUs: caption.endUs, words: raw.map((word) => ({ id: id("word"), text: word.text, startUs: word.startUs, endUs: word.endUs })) };
    }),
  };
}

export function captionsForTimeline(document: TranscriptDocument, item: TimelineItem): Caption[] {
  return document.segments.flatMap((segment) => {
    const words = segment.words.filter((word) => !word.removed);
    if (!words.length) return [];
    const startUs = timelineTimeForSource(item, words[0].startUs), endUs = timelineTimeForSource(item, words[words.length - 1].endUs);
    return [{ id: id("caption"), startUs: Math.min(startUs, endUs), endUs: Math.max(startUs, endUs), text: words.map((word) => word.text).join(" "), words: words.map((word) => {
      const from = timelineTimeForSource(item, word.startUs), to = timelineTimeForSource(item, word.endUs);
      return { text: word.text, startUs: Math.min(from, to), endUs: Math.max(from, to) };
    }), style: { ...defaultCaptionStyle(), displayMode: "phrase" as const, animation: "pop" as const } }];
  }).filter((caption) => caption.endUs > item.startUs && caption.startUs < item.startUs + item.durationUs);
}

export function transcriptWords(document?: TranscriptDocument): TranscriptWord[] { return document?.segments.flatMap((segment) => segment.words) ?? []; }
export function normalizedWord(value: string) { return value.toLocaleLowerCase().replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, ""); }
export function isFillerWord(word: TranscriptWord, terms: string[]) { const normalized = normalizedWord(word.text); return terms.some((term) => normalized === normalizedWord(term)); }
export function stableParametersHash(value: unknown) { const input = JSON.stringify(value); let hash = 0x811c9dc5; for (let index = 0; index < input.length; index += 1) { hash ^= input.charCodeAt(index); hash = Math.imul(hash, 0x01000193); } return (hash >>> 0).toString(16).padStart(8, "0"); }

function distributeWords(text: string, startUs: number, endUs: number) {
  const words = text.trim().split(/\s+/).filter(Boolean), duration = Math.max(words.length, endUs - startUs);
  return words.map((word, index) => ({ text: word, startUs: Math.round(startUs + duration * index / Math.max(1, words.length)), endUs: Math.round(startUs + duration * (index + 1) / Math.max(1, words.length)) }));
}