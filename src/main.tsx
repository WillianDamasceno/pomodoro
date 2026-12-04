import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import Preferences from "./Preferences";
import { readTimerDurations } from "./timerPreferences";

const isPreferences = new URLSearchParams(window.location.search).get("view") === "preferences";
if (isPreferences) document.title = "Preferences";

const root = ReactDOM.createRoot(document.getElementById("root") as HTMLElement);
void readTimerDurations().then((durations) => {
  root.render(
    <React.StrictMode>
      {isPreferences ? <Preferences durations={durations} /> : <App initialDurations={durations} />}
    </React.StrictMode>,
  );
});
