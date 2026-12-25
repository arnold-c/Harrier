import "./api/server-install";
import { mount } from "svelte";
import { installAthleteHeader } from "./api/athlete";
import App from "./app/App.svelte";
import { backUpWhenThePageCloses } from "./app/library";
import { startAppearance } from "./lib/appearance";
import { followThemeStreams } from "./lib/theme-streams";
import { openAthleteAtStart } from "./state/athletes";
import "./styles.css";

startAppearance();
followThemeStreams();
backUpWhenThePageCloses();
// Every command carries the window's athlete, so it is opened first.
installAthleteHeader();
openAthleteAtStart()
  .catch((e) => console.error("opening the athlete:", e))
  .finally(() => mount(App, { target: document.getElementById("app")! }));
