import { afterEach, describe, expect, it, vi } from "vitest";
import { backUpWhenThePageCloses } from "../src/app/library";

afterEach(() => {
  document.head.innerHTML = "";
  vi.unstubAllGlobals();
});

function closePage(persisted = false): void {
  const e = new Event("pagehide");
  Object.defineProperty(e, "persisted", { value: persisted });
  window.dispatchEvent(e);
}

// The listener stays on the shared window, so the app's case runs first.
describe("backing up when a page closes", () => {
  it("leaves the app's own library to the app", () => {
    const fetch = vi.fn(async () => new Response("null"));
    vi.stubGlobal("fetch", fetch);
    backUpWhenThePageCloses(window);
    closePage();
    expect(fetch).not.toHaveBeenCalled();
  });

  it("tells the server that served the page, once it is closed", () => {
    const fetch = vi.fn(async () => new Response("null"));
    vi.stubGlobal("fetch", fetch);
    document.head.innerHTML = '<meta name="harrier-server" content="0.1.0">';
    backUpWhenThePageCloses(window);
    closePage(true);
    expect(fetch).not.toHaveBeenCalled();
    closePage();
    expect(fetch).toHaveBeenCalledWith("/api/invoke/back_up_on_close", expect.objectContaining({ method: "POST", keepalive: true }));
  });
});
