import { afterEach, describe, expect, it } from "vitest";
import { autocomplete } from "../src/lib/autocomplete";
import { fuzzyFilter, fuzzyScore } from "../src/lib/fuzzy";

const CODES = ["Easy 45min", "5x10min Z4 efforts", "Zone 2 ride 4h", "Tempo 2x20min", "5x10min easy"];

describe("fuzzyScore", () => {
  it("finds every word in any order, skipping letters within a word", () => {
    for (const q of ["5x10min", "5x10 z4", "z4 5x10", "5x10z4", "5X10MIN"]) {
      expect(fuzzyScore(q, "5x10min Z4 efforts"), q).not.toBeNull();
    }
    expect(fuzzyScore("tmpo", "Tempo 2x20min")).not.toBeNull();
    expect(fuzzyScore("5x10 z5", "5x10min Z4 efforts")).toBeNull();
    expect(fuzzyScore("4z", "Z4")).toBeNull();
  });

  it("ranks whole words above scattered letters", () => {
    expect(fuzzyScore("z4", "5x10min Z4 efforts")!).toBeGreaterThan(fuzzyScore("z4", "Zone 2 ride 4h")!);
  });
});

describe("fuzzyFilter", () => {
  it("keeps the given order for a blank query", () => {
    expect(fuzzyFilter("  ", CODES, 2)).toEqual(CODES.slice(0, 2));
  });

  it("finds a code from a fragment, best match first", () => {
    expect(fuzzyFilter("5x10min", CODES)).toEqual(["5x10min easy", "5x10min Z4 efforts"]);
    expect(fuzzyFilter("5x10 z4", CODES)).toEqual(["5x10min Z4 efforts"]);
    expect(fuzzyFilter("z4", CODES)[0]).toBe("5x10min Z4 efforts");
    expect(fuzzyFilter("nothing like it", CODES)).toEqual([]);
  });
});

describe("autocomplete", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  function setup() {
    const input = document.createElement("input");
    document.body.append(input);
    const picked: string[] = [];
    const handle = autocomplete(input, { source: () => CODES, onpick: (v) => picked.push(v) });
    const list = document.querySelector<HTMLUListElement>("ul.autocomplete")!;
    const type = (text: string) => {
      input.value = text;
      input.dispatchEvent(new Event("input"));
    };
    const key = (k: string) => input.dispatchEvent(new KeyboardEvent("keydown", { key: k, cancelable: true }));
    return { input, picked, handle, list, type, key };
  }

  it("suggests fuzzy matches and picks one with the keyboard", async () => {
    const { input, picked, list, type, key } = setup();
    input.focus();
    await Promise.resolve();
    expect(list.hidden).toBe(false);
    type("5x10 z4");
    expect([...list.children].map((li) => li.textContent)).toEqual(["5x10min Z4 efforts"]);
    key("ArrowDown");
    key("Enter");
    expect(input.value).toBe("5x10min Z4 efforts");
    expect(picked).toEqual(["5x10min Z4 efforts"]);
    expect(list.hidden).toBe(true);
  });

  it("picks with the mouse, closes on blur and cleans up", async () => {
    const { input, picked, handle, list, type } = setup();
    input.focus();
    await Promise.resolve();
    type("tempo");
    list.children[0].dispatchEvent(new MouseEvent("mousedown", { cancelable: true }));
    expect(picked).toEqual(["Tempo 2x20min"]);
    type("easy");
    expect(list.hidden).toBe(false);
    input.blur();
    expect(list.hidden).toBe(true);
    handle.destroy();
    expect(document.querySelector("ul.autocomplete")).toBeNull();
  });
});
