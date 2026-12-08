import { get } from "svelte/store";
import { describe, expect, it } from "vitest";
import { askConfirm, askText, asks } from "../src/lib/ask";

describe("in-app dialogs", () => {
  it("queues a text question and resolves with the answer", async () => {
    const answer = askText("Segment name", "Climb");
    const [ask] = get(asks);
    expect(ask).toMatchObject({ kind: "text", title: "Segment name", value: "Climb" });
    if (ask.kind === "text") ask.resolve("Big climb");
    expect(await answer).toBe("Big climb");
    expect(get(asks)).toEqual([]);
  });

  it("shows questions one after another", async () => {
    const first = askConfirm("Delete?", { action: "Delete", danger: true });
    const second = askText("Name");
    expect(get(asks).map((a) => a.title)).toEqual(["Delete?", "Name"]);
    const [a] = get(asks);
    if (a.kind === "confirm") a.resolve(false);
    expect(await first).toBe(false);
    const [b] = get(asks);
    if (b.kind === "text") b.resolve(null);
    expect(await second).toBeNull();
  });
});
