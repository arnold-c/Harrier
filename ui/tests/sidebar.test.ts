import { describe, expect, it } from "vitest";
import { clampWidth, loadSidebar, saveSidebar } from "../src/layout/sidebar";

describe("sidebar", () => {
  it("keeps the width within its limits and the window", () => {
    expect(clampWidth(100, 200, 640, 2000)).toBe(200);
    expect(clampWidth(900, 200, 640, 2000)).toBe(640);
    expect(clampWidth(500, 200, 640, 700)).toBe(420);
    expect(clampWidth(321.4, 200, 640, 2000)).toBe(321);
  });

  it("remembers the state per view and ignores bad values", () => {
    localStorage.clear();
    expect(loadSidebar("activities")).toBeNull();
    saveSidebar("activities", { width: 360, collapsed: true });
    expect(loadSidebar("activities")).toEqual({ width: 360, collapsed: true });
    expect(loadSidebar("overview")).toBeNull();
    localStorage.setItem("harrier.sidebar.overview", "{not json");
    expect(loadSidebar("overview")).toBeNull();
    localStorage.setItem("harrier.sidebar.overview", JSON.stringify({ width: "wide" }));
    expect(loadSidebar("overview")).toBeNull();
  });
});
