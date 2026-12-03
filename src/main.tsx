import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";

const isPreferences = new URLSearchParams(window.location.search).get("view") === "preferences";
if (isPreferences) document.title = "Preferences";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isPreferences ? <main aria-label="Preferences" /> : <App />}
  </React.StrictMode>,
);
