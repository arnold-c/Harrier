import { describe, expect, it } from "vitest";
import { inSpan, monthRange, shift, shiftSpan, spanRange, weekOf, weekRange, weekdayNames } from "../src/lib/calendar";

describe("calendar ranges", () => {
  it("finds the start of the week", () => {
    // 2025-03-05 is a Wednesday.
    expect(weekOf("2025-03-05", "mon")).toBe("2025-03-03");
    expect(weekOf("2025-03-05", "sun")).toBe("2025-03-02");
    expect(weekOf("2025-03-05", "sat")).toBe("2025-03-01");
    expect(weekOf("2025-03-03", "mon")).toBe("2025-03-03");
  });

  it("covers the month in whole weeks", () => {
    expect(monthRange("2025-03-15", "mon")).toEqual({ from: "2025-02-24", to: "2025-04-06" });
    expect(weekRange("2025-03-05", "mon")).toEqual({ from: "2025-03-03", to: "2025-03-09" });
  });

  it("names weekdays from the chosen start", () => {
    expect(weekdayNames("sun")[0]).toBe("Sun");
    expect(weekdayNames("mon")[6]).toBe("Sun");
  });

  it("shows a week or the weeks covering a month", () => {
    expect(spanRange("2025-03-05", "week", "mon")).toEqual(weekRange("2025-03-05", "mon"));
    expect(spanRange("2025-03-15", "1mo", "mon")).toEqual(monthRange("2025-03-15", "mon"));
    expect(shiftSpan("2025-01-31", "1mo", 1)).toBe("2025-02-01");
    expect(shiftSpan("2025-01-31", "week", -1)).toBe("2025-01-24");
    expect(inSpan("2025-02-24", "2025-03-15", "1mo")).toBe(false);
    expect(inSpan("2025-02-24", "2025-03-01", "week")).toBe(true);
  });

  it("moves by month and week", () => {
    expect(shift("2025-01-31", "month", 1)).toBe("2025-02-01");
    expect(shift("2025-01-31", "week", -1)).toBe("2025-01-24");
  });
});
