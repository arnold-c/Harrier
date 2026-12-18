import { describe, expect, it } from "vitest";
import { dayLabel, inSpan, monthRange, monthShade, shift, shiftSpan, spanRange, spanTitle, weekOf, weekRange, weekdayNames, wheelSteps } from "../src/lib/calendar";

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

  it("shows weeks from the anchor's week, scrolling a week at a time", () => {
    // 2025-03-05 is a Wednesday.
    expect(spanRange("2025-03-05", "4w", "mon")).toEqual({ from: "2025-03-03", to: "2025-03-30" });
    expect(spanRange("2025-03-05", "2w", "sun")).toEqual({ from: "2025-03-02", to: "2025-03-15" });
    expect(shiftSpan("2025-03-05", "4w", 1)).toBe("2025-03-12");
    expect(inSpan("2025-03-30", "2025-03-05", "4w")).toBe(true);
  });

  it("shows whole weeks covering two or three months, scrolling a month at a time", () => {
    expect(spanRange("2025-03-15", "2mo", "mon")).toEqual({ from: "2025-02-24", to: "2025-05-04" });
    expect(spanRange("2025-11-15", "3mo", "mon")).toEqual({ from: "2025-10-27", to: "2026-02-01" });
    expect(shiftSpan("2025-03-15", "3mo", 1)).toBe("2025-04-01");
    expect(inSpan("2025-04-30", "2025-03-15", "2mo")).toBe(true);
    expect(inSpan("2025-05-01", "2025-03-15", "2mo")).toBe(false);
    expect(inSpan("2025-02-28", "2025-03-15", "2mo")).toBe(false);
  });

  it("shades alternate months from the active one in spans covering several", () => {
    expect(monthShade("2025-03-31", "2025-03-05", "4w")).toBe("active");
    expect(monthShade("2025-02-28", "2025-03-05", "4w")).toBe("other");
    expect(monthShade("2026-01-01", "2025-11-15", "3mo")).toBe("active");
    expect(monthShade("2025-12-31", "2025-11-15", "3mo")).toBe("other");
    expect(monthShade("2025-10-31", "2025-11-15", "3mo")).toBe("other");
    expect(monthShade("2025-04-01", "2025-03-01", "2mo")).toBe("other");
    expect(monthShade("2025-02-01", "2025-02-01", "1mo")).toBeNull();
    expect(monthShade("2025-02-01", "2025-02-01", "week")).toBeNull();
  });

  it("titles spans by their dates or months", () => {
    expect(spanTitle("2025-11-15", "3mo", "mon")).toMatch(/2025.*–.*2026/);
    expect(spanTitle("2025-12-30", "4w", "mon")).toMatch(/2025.*–.*2026/);
    expect(dayLabel("2025-03-01", false)).not.toBe("1");
    expect(dayLabel("2025-03-02", false)).toBe("2");
  });

  it("turns sideways wheel movement into whole steps", () => {
    expect(wheelSteps(0, 50)).toEqual({ steps: 0, carried: 50 });
    expect(wheelSteps(50, 50)).toEqual({ steps: 1, carried: 20 });
    expect(wheelSteps(0, -170)).toEqual({ steps: -2, carried: -10 });
  });

  it("moves by month and week", () => {
    expect(shift("2025-01-31", "month", 1)).toBe("2025-02-01");
    expect(shift("2025-01-31", "week", -1)).toBe("2025-01-24");
  });
});
