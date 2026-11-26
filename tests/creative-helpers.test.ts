import { describe, expect, it } from "vitest";
import { parseCaptionFile } from "../src/lib/captions";
import { groupWordCues, suggestDialogueHighlight } from "../src/lib/transcript";

describe("creative helpers", () => {
  it("keeps unequal Whisper cue timings when grouping words into captions", () => {
    const cues = parseCaptionFile("1\n00:00:00,150 --> 00:00:00,980\nOpenFrame\n\n2\n00:00:01,010 --> 00:00:01,140\ncuts\n");
    const [caption] = groupWordCues(cues);
    expect(caption.text).toBe("OpenFrame cuts");
    expect(caption.words).toEqual([
      { text: "OpenFrame", startUs: 150_000, endUs: 980_000 },
      { text: "cuts", startUs: 1_010_000, endUs: 1_140_000 },
    ]);
  });

  it("finds a speech-dense highlight within source bounds and rejects short clips", () => {
    const words = Array.from({ length: 65 }, (_, index) => ({
      id: String(index), text: index < 10 ? "umm" : "useful", startUs: (index + 40) * 1_000_000, endUs: (index + 40) * 1_000_000 + 500_000,
    }));
    expect(suggestDialogueHighlight(words, 40_000_000, 60_000_000)).toBeUndefined();
    const result = suggestDialogueHighlight(words, 40_000_000, 120_000_000)!;
    expect(result.startUs).toBeGreaterThanOrEqual(50_000_000);
    expect(result.endUs).toBeLessThanOrEqual(120_000_000);
    expect(result.endUs - result.startUs).toBeGreaterThanOrEqual(30_000_000);
  });
});
