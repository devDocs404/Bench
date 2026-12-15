import { mount, type Component } from "svelte";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./app.css";

// Viewer windows (a double-clicked .stl) load only the 3D viewer, not the whole app.
const isViewer = getCurrentWindow().label.startsWith("viewer-");
const { default: Root } = (isViewer ? await import("./ViewerApp.svelte") : await import("./App.svelte")) as {
  default: Component;
};

export default mount(Root, { target: document.getElementById("app")! });
