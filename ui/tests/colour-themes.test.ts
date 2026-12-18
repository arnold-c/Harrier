import { mount, tick, unmount } from "svelte";
import { get } from "svelte/store";
import { afterEach, describe, expect, it } from "vitest";
import { deleteTheme, saveTheme, userThemes } from "../src/lib/appearance";
import { BUILTIN_THEMES } from "../src/lib/themes";
import type { ColourTheme } from "../src/lib/themes";
import ColourThemes from "../src/views/settings/ColourThemes.svelte";

const mine: ColourTheme = { id: "mine", name: "Mine", scheme: "light", colours: { bg: "#eeeeee" } };
const sepia = BUILTIN_THEMES.find((t) => t.id === "sepia")!;
const dark = BUILTIN_THEMES.find((t) => t.id === "dark")!;

const settle = async () => {
  await new Promise((r) => setTimeout(r));
  await tick();
};
const button = (text: string) => [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === text)!;
const input = (label: string) => document.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!;
const bg = () => get(userThemes).find((t) => t.id === "mine")?.colours.bg;

function type(el: HTMLInputElement, value: string) {
  el.value = value;
  el.dispatchEvent(new Event("change", { bubbles: true }));
}

const press = (init: KeyboardEventInit) => window.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyZ", key: "z", metaKey: true, bubbles: true, cancelable: true, ...init }));

describe("colour themes", () => {
  let component: ReturnType<typeof mount> | null = null;
  afterEach(async () => {
    if (component) void unmount(component);
    component = null;
    document.body.innerHTML = "";
    await deleteTheme("mine");
  });

  it("undoes and redoes edits to a theme, with buttons or keys", async () => {
    await saveTheme(mine);
    component = mount(ColourThemes, { target: document.body });
    await tick();
    button("Edit").click();
    await tick();
    expect(button("Undo").disabled).toBe(true);

    type(input("Background CSS colour"), "#111111");
    await settle();
    type(input("Background CSS colour"), "#222222");
    await settle();
    expect(bg()).toBe("#222222");

    button("Undo").click();
    await settle();
    expect(bg()).toBe("#111111");
    press({});
    await settle();
    expect(bg()).toBe("#eeeeee");
    expect(button("Undo").disabled).toBe(true);

    press({ shiftKey: true });
    await settle();
    expect(bg()).toBe("#111111");
    button("Redo").click();
    await settle();
    expect(bg()).toBe("#222222");
    expect(button("Redo").disabled).toBe(true);
  });

  it("edits the theme's stream colours in their own section, with undo", async () => {
    await saveTheme(mine);
    component = mount(ColourThemes, { target: document.body });
    await tick();
    button("Edit").click();
    await tick();
    const streams = () => get(userThemes).find((t) => t.id === "mine")?.streams ?? {};
    expect(document.querySelector('section[aria-label="Stream colours of Mine"]')).not.toBeNull();

    type(input("Heart rate colour"), "#112233");
    await settle();
    expect(streams()).toEqual({ hr: "#112233" });

    const name = input("Field name");
    name.value = "stance_time";
    name.dispatchEvent(new Event("input", { bubbles: true }));
    await tick();
    button("Add").click();
    await settle();
    expect(Object.keys(streams())).toEqual(["hr", "stance_time"]);
    expect(input("Stance time colour")).not.toBeNull();

    button("Undo").click();
    await settle();
    expect(streams()).toEqual({ hr: "#112233" });
  });

  it("shows built-in colours read only in a sidebar that starts closed", async () => {
    await saveTheme(mine);
    component = mount(ColourThemes, { target: document.body });
    await tick();
    button("Edit").click();
    await tick();
    expect(document.querySelector("aside")).toBeNull();

    const toggle = button("‹ Built-in colours");
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    toggle.click();
    await tick();

    // It shows the built-in theme of the edited theme's scheme.
    const viewed = input("Background CSS colour in Sepia");
    expect(viewed.value).toBe(sepia.colours.bg);
    expect(viewed.readOnly).toBe(true);
    expect(input("Background CSS colour").readOnly).toBe(false);

    const pick = document.querySelector<HTMLSelectElement>("aside select")!;
    pick.value = "dark";
    pick.dispatchEvent(new Event("change", { bubbles: true }));
    await tick();
    expect(input("Background CSS colour in Dark").value).toBe(dark.colours.bg);

    button("Hide built-in colours ›").click();
    await tick();
    expect(document.querySelector("aside")).toBeNull();
  });
});
