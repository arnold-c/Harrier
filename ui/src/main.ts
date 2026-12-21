import "./api/server-install";
import { mount } from "svelte";
import App from "./app/App.svelte";
import { startAppearance } from "./lib/appearance";
import { followThemeStreams } from "./lib/theme-streams";
import "./styles.css";

startAppearance();
followThemeStreams();
const app = mount(App, { target: document.getElementById("app")! });

export default app;
