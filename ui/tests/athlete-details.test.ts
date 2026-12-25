import { afterEach, describe, expect, it, vi } from "vitest";
import { saveAthlete } from "../src/app/athlete";

const saved = {
  id: 1,
  name: "Ada",
  sex: "female",
  birth_year: 1990,
  height_cm: 170,
  default_weight_kg: 60,
  zone_priorities: [{ sport: null, sub_sport: null, kinds: ["hr"] }],
};

function fakeBackend() {
  const invoke = vi.fn(async (cmd: string, _args?: unknown) => (cmd === "athlete_get" ? structuredClone(saved) : null));
  const internals = {};
  Object.defineProperty(internals, "invoke", { value: invoke });
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = internals;
  return invoke;
}

afterEach(() => {
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
});

describe("saving the athlete's details", () => {
  it("saves a change onto the details as saved, leaving the rest alone", async () => {
    const invoke = fakeBackend();
    const result = await saveAthlete({ height_cm: 180 });
    const update = invoke.mock.calls.find(([cmd]) => cmd === "athlete_update");
    expect(update?.[1]).toEqual({ athlete: { ...saved, height_cm: 180 } });
    expect(result).toEqual({ ...saved, height_cm: 180 });
  });
});
