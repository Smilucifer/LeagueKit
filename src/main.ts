import { createApp } from "vue";
import { createPinia } from "pinia";
import App from "./App.vue";
import "./styles/tokens.css";
import type { SurfaceName } from "./types/ipc";

const VALID_SURFACES: SurfaceName[] = [
  "main",
  "overlay-draft",
  "overlay-augments",
  "overlay-build",
  "overlay-players",
  "overlay-death",
];

const params = new URLSearchParams(window.location.search);
const raw = params.get("surface") as SurfaceName | null;
const surface: SurfaceName = raw && VALID_SURFACES.includes(raw) ? raw : "main";
document.documentElement.dataset.surface = surface;

const app = createApp(App, { surface });
app.use(createPinia());
app.mount("#app");
