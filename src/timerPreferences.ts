import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export const modes = {
  focus: { label: "Focus", minutes: 25 },
  shortBreak: { label: "Short break", minutes: 5 },
  longBreak: { label: "Long break", minutes: 15 },
};

export type Mode = keyof typeof modes;
export type TimerDurations = Record<Mode, number>;
export type AppPreferences = TimerDurations & {
  keepRunningInBackground: boolean;
  showTimerOnCompletion: boolean;
};
export const timerModes: Mode[] = ["focus", "shortBreak", "longBreak"];
const durationStorageKey = "pomodoro.timer-durations";
export const minDuration = 1;
export const maxDuration = 99;

export function isTimerDuration(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value)
    && value >= minDuration && value <= maxDuration;
}

export async function readPreferences(): Promise<AppPreferences> {
  let saved: Partial<Record<keyof AppPreferences, unknown>> | null = null;
  try {
    saved = isTauri()
      ? await invoke<Partial<AppPreferences> | null>("load_preferences")
      : JSON.parse(localStorage.getItem(durationStorageKey) ?? "null");
  } catch {
    // Missing, invalid, or unavailable storage falls back to the defaults.
  }

  const durationFor = (mode: Mode) => {
    const value = saved?.[mode];
    return isTimerDuration(value) ? value : modes[mode].minutes;
  };
  return {
    focus: durationFor("focus"),
    shortBreak: durationFor("shortBreak"),
    longBreak: durationFor("longBreak"),
    keepRunningInBackground: saved?.keepRunningInBackground === true,
    showTimerOnCompletion: saved?.showTimerOnCompletion !== false,
  };
}

export async function savePreferences(preferences: AppPreferences) {
  if (isTauri()) {
    await invoke("save_preferences", { preferences });
  } else {
    localStorage.setItem(durationStorageKey, JSON.stringify(preferences));
  }
}

export function watchTimerDurations(apply: (durations: TimerDurations) => void) {
  let disposed = false;
  if (!isTauri()) {
    const storageChanged = (event: StorageEvent) => {
      if (event.key !== durationStorageKey && event.key !== null) return;
      void readPreferences().then((durations) => {
        if (!disposed) apply(durations);
      });
    };
    window.addEventListener("storage", storageChanged);
    return () => {
      disposed = true;
      window.removeEventListener("storage", storageChanged);
    };
  }

  let receivedChange = false;
  const listener = listen<TimerDurations>("timer-durations-changed", ({ payload }) => {
    receivedChange = true;
    if (!disposed) apply(payload);
  });
  // Read again after subscribing to catch a save made while the timer was opening.
  void listener.then(async () => {
    const latest = await readPreferences();
    if (!disposed && !receivedChange) apply(latest);
  }, (error) => console.error("Could not watch timer durations", error));

  return () => {
    disposed = true;
    void listener.then((unlisten) => unlisten(), () => {});
  };
}
