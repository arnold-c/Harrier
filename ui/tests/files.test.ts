import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { get } from "svelte/store";
import { downloadUrl, newDownload, onFileDrop, upload } from "../src/api/files";
import { asks } from "../src/lib/ask";
import { chooseLocation, pickActivityFiles, pickFolder, saveFile } from "../src/lib/dialog";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
}

/** A file as a folder pick gives it, with its path within the folder. */
function inFolder(path: string, text = "x"): File {
  const file = new File([text], path.split("/").pop()!);
  Object.defineProperty(file, "webkitRelativePath", { value: path });
  return file;
}

/** Makes the next file picker choose `files`. */
function pickerChooses(files: File[]): void {
  vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
    Object.defineProperty(this, "files", { value: files });
    this.dispatchEvent(new Event("change"));
  });
}

/** A server that saves uploads under /srv/lib/uploads. */
function server() {
  return vi.fn(async (url: string, _init?: RequestInit) => {
    const upload = /^\/api\/uploads\/([^/]+)\/(.+)$/.exec(url);
    if (upload) {
      const folder = `/srv/lib/uploads/${upload[1]}`;
      return json({ path: `${folder}/${decodeURIComponent(upload[2])}`, folder });
    }
    if (url === "/api/downloads") return json({ batch: "b1", folder: "/srv/lib/downloads/b1" });
    return json({ message: "not found" }, 404);
  });
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  document.head.innerHTML = "";
});

describe("server files", () => {
  it("uploads each file under one batch, keeping folder paths", async () => {
    const send = server();
    const got = await upload([inFolder("Athlete/config/body.json"), inFolder("Athlete/activities/a ride.fit")], send);
    const urls = send.mock.calls.map(([url]) => url);
    const batch = urls[0].split("/")[3];
    expect(urls).toEqual([`/api/uploads/${batch}/Athlete/config/body.json`, `/api/uploads/${batch}/Athlete/activities/a%20ride.fit`]);
    expect(send.mock.calls[0][1]?.method).toBe("POST");
    expect(got).toEqual({
      folder: `/srv/lib/uploads/${batch}`,
      paths: [`/srv/lib/uploads/${batch}/Athlete/config/body.json`, `/srv/lib/uploads/${batch}/Athlete/activities/a ride.fit`],
      root: `/srv/lib/uploads/${batch}/Athlete`,
    });
  });

  it("uploads nothing for no files, and says why an upload failed", async () => {
    expect(await upload([], server())).toBeNull();
    const failing = vi.fn(async () => json({ message: "too large" }, 400));
    await expect(upload([new File(["x"], "a.fit")], failing)).rejects.toEqual({ message: "too large" });
  });

  it("makes folders for commands to write into", async () => {
    expect(await newDownload(server())).toEqual({ batch: "b1", folder: "/srv/lib/downloads/b1" });
    expect(downloadUrl("b1")).toBe("/api/downloads/b1");
    expect(downloadUrl("b1", "my plan.json")).toBe("/api/downloads/b1/my%20plan.json");
  });

  it("hands dropped files over", () => {
    const hovering: boolean[] = [];
    const dropped: File[][] = [];
    const stop = onFileDrop(window, (on) => hovering.push(on), (files) => dropped.push(files));
    const file = new File(["x"], "a.fit");
    const transfer = { types: ["Files"], files: [file] };
    window.dispatchEvent(Object.assign(new Event("dragover", { cancelable: true }), { dataTransfer: transfer }));
    window.dispatchEvent(Object.assign(new Event("drop", { cancelable: true }), { dataTransfer: transfer }));
    expect(hovering).toEqual([true, false]);
    expect(dropped).toEqual([[file]]);
    stop();
    window.dispatchEvent(Object.assign(new Event("drop", { cancelable: true }), { dataTransfer: transfer }));
    expect(dropped).toHaveLength(1);
  });
});

describe("dialogs on a page a server served", () => {
  beforeEach(() => {
    document.head.innerHTML = '<meta name="harrier-server" content="0.1.0">';
    vi.stubGlobal("fetch", server());
  });

  it("uploads picked activity files", async () => {
    pickerChooses([new File(["x"], "ride.fit")]);
    const paths = await pickActivityFiles();
    expect(paths).toHaveLength(1);
    expect(paths[0]).toMatch(/^\/srv\/lib\/uploads\/[^/]+\/ride\.fit$/);
  });

  it("gives a picked folder's path on the server", async () => {
    pickerChooses([inFolder("Athlete/config/a.json")]);
    expect(await pickFolder()).toMatch(/^\/srv\/lib\/uploads\/[^/]+\/Athlete$/);
  });

  it("returns nothing when the picker is cancelled", async () => {
    vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
      this.dispatchEvent(new Event("cancel"));
    });
    expect(await pickActivityFiles()).toEqual([]);
  });

  it("writes into a download folder, then downloads the file", async () => {
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    const target = (await saveFile("FIT workout", ["fit"], "2026-01-01 Intervals.fit"))!;
    expect(target.path).toBe("/srv/lib/downloads/b1/2026-01-01 Intervals.fit");
    expect(click).not.toHaveBeenCalled();
    await target.finish();
    const link = click.mock.instances[0] as unknown as HTMLAnchorElement;
    expect(link.getAttribute("href")).toBe("/api/downloads/b1/2026-01-01%20Intervals.fit");
    expect(link.download).toBe("2026-01-01 Intervals.fit");
  });

  it("chooses settings' paths by looking through the server's folders", async () => {
    const chosen = chooseLocation("file", "Food tracker database", { extensions: ["sqlite"], current: "/Users/me/food.sqlite" });
    const ask = get(asks)[0];
    expect(ask.kind).toBe("path");
    if (ask.kind !== "path") return;
    expect(ask.request).toEqual({
      kind: "file",
      title: "Food tracker database",
      extensions: ["sqlite"],
      current: "/Users/me/food.sqlite",
      name: undefined,
      backup: false,
    });
    ask.resolve("/Users/me/other.sqlite");
    expect(await chosen).toBe("/Users/me/other.sqlite");
    expect(get(asks)).toEqual([]);
  });

  it("limits the backup folder to the server's backup roots", async () => {
    const chosen = chooseLocation("folder", "Folder for backups", { backup: true });
    const ask = get(asks)[0];
    expect(ask.kind === "path" && ask.request.backup).toBe(true);
    if (ask.kind === "path") ask.resolve(null);
    expect(await chosen).toBeNull();
  });
});
