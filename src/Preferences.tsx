import { useState, type FormEvent } from "react";
import {
  isTimerDuration,
  maxDuration,
  minDuration,
  modes,
  savePreferences,
  timerModes,
  type AppPreferences,
} from "./timerPreferences";

function Preferences({ preferences }: { preferences: AppPreferences }) {
  const [message, setMessage] = useState("");
  const [saving, setSaving] = useState(false);

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const fields = new FormData(event.currentTarget);
    const next = {
      focus: Number(fields.get("focus")),
      shortBreak: Number(fields.get("shortBreak")),
      longBreak: Number(fields.get("longBreak")),
      keepRunningInBackground: fields.has("keepRunningInBackground"),
      showTimerOnCompletion: fields.has("showTimerOnCompletion"),
    };
    if (!timerModes.every((mode) => isTimerDuration(next[mode]))) {
      setMessage(`Enter a whole number from ${minDuration} to ${maxDuration} for each duration.`);
      return;
    }
    setSaving(true);
    try {
      await savePreferences(next);
      setMessage("Saved");
    } catch {
      setMessage("Could not save your preferences.");
    } finally {
      setSaving(false);
    }
  }

  return (
    <main className="app preferences" aria-labelledby="duration-heading">
      <h1 id="duration-heading">Timer durations</h1>
      <form onSubmit={save} onChange={() => setMessage("")}>
        <div className="duration-fields">
          {timerModes.map((mode) => (
            <div className="duration-field" key={mode}>
              <label htmlFor={mode}>{modes[mode].label}</label>
              <div className="duration-input">
                <input
                  id={mode}
                  name={mode}
                  type="number"
                  min={minDuration}
                  max={maxDuration}
                  step={1}
                  required
                  defaultValue={preferences[mode]}
                  aria-describedby={`${mode}-unit`}
                />
                <span id={`${mode}-unit`}>min</span>
              </div>
            </div>
          ))}
        </div>
        <label className="checkbox-preference">
          <input type="checkbox" name="keepRunningInBackground" defaultChecked={preferences.keepRunningInBackground} />
          Keep running in the background
        </label>
        <label className="checkbox-preference">
          <input type="checkbox" name="showTimerOnCompletion" defaultChecked={preferences.showTimerOnCompletion} />
          Show timer window when a timer ends
        </label>
        <div className="preferences-actions">
          <span className="preferences-status" role="status">{message}</span>
          <button className="primary-button" type="submit" disabled={saving}>Save</button>
        </div>
      </form>
    </main>
  );
}

export default Preferences;
