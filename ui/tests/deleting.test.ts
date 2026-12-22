import { describe, expect, it } from "vitest";
import { deleteEach, deleteQuestion, nextAfterRemoving } from "../src/lib/deleting";

const activity = { one: "activity", many: "activities" };

describe("deleteQuestion", () => {
  it("names one thing and counts several", () => {
    expect(deleteQuestion(["Morning ride"], activity)).toBe("Delete the activity “Morning ride”?");
    expect(deleteQuestion(["a", "b", "c"], activity)).toBe("Delete 3 activities?");
  });

  it("adds the note in the right number", () => {
    const note = { one: "Its file is kept.", many: "Their files are kept." };
    expect(deleteQuestion(["a"], activity, note)).toBe("Delete the activity “a”? Its file is kept.");
    expect(deleteQuestion(["a", "b"], activity, note)).toBe("Delete 2 activities? Their files are kept.");
  });
});

describe("deleteEach", () => {
  it("deletes in order and carries on past failures", async () => {
    const seen: number[] = [];
    const out = await deleteEach([1, 2, 3], async (id) => {
      seen.push(id);
      if (id === 2) throw new Error("locked");
    }, (e) => (e as Error).message);
    expect(seen).toEqual([1, 2, 3]);
    expect(out).toEqual({ deleted: [1, 3], failed: 1, error: "locked" });
  });
});

describe("nextAfterRemoving", () => {
  const rows = [1, 2, 3, 4, 5];

  it("keeps a selection that stays", () => {
    expect(nextAfterRemoving(rows, [2], 4)).toBe(4);
    expect(nextAfterRemoving(rows, [2], null)).toBeNull();
  });

  it("moves to the next row left, else the one before", () => {
    expect(nextAfterRemoving(rows, [2, 3], 2)).toBe(4);
    expect(nextAfterRemoving(rows, [4, 5], 5)).toBe(3);
    expect(nextAfterRemoving(rows, rows, 3)).toBeNull();
  });
});
