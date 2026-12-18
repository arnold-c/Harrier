import { mount } from "svelte";
import App from "./app/App.svelte";
import { startAppearance } from "./lib/appearance";
import "./styles.css";

startAppearance();
const app = mount(App, { target: document.getElementById("app")! });

export default app;
