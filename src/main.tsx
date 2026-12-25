import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import ProgressApp from "./ProgressApp";
import "./styles.css";

// The small instant-action progress window loads the same bundle;
// route by window label so the main UI never renders there.
const label = new URLSearchParams(window.location.search).has("mock")
  ? "progress"
  : "__TAURI_INTERNALS__" in window
    ? getCurrentWindow().label
    : "main";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {label === "progress" ? <ProgressApp /> : <App />}
  </React.StrictMode>
);
