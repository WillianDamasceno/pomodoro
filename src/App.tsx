import { useEffect, useEffectEvent, useRef, useState, type CSSProperties, type MouseEvent } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { modes, watchTimerDurations, type Mode, type TimerDurations } from "./timerPreferences";
import "./App.css";

const speeds = [1, 2, 4, 8, 16] as const;
type Speed = (typeof speeds)[number];
type TimerAction = "Start" | "Pause" | "Resume" | "Reset" | "Skip";

const roundsPerCycle = 3;

type Timer = {
  mode: Mode;
  durations: TimerDurations;
  durationMs: number;
  previousFocusMs: number;
  remainingMs: number;
  deadline: number | null;
  started: boolean;
  speed: Speed;
  rounds: number;
  completions: number;
  completionMessage: string | null;
  announcement: string;
};

function primaryTimerAction(timer: Timer) {
  if (timer.deadline !== null) return "Pause";
  return timer.started ? "Resume" : "Start";
}

function nextMode(mode: Mode, rounds: number): Mode {
  if (mode !== "focus") return "focus";
  return rounds === roundsPerCycle ? "longBreak" : "shortBreak";
}

function readyTimer(timer: Timer, mode = timer.mode): Timer {
  const durationMs = timer.durations[mode] * 60_000;
  return { ...timer, mode, durationMs, remainingMs: durationMs, deadline: null, started: false };
}

function advanceTimer(timer: Timer): Timer {
  const mode = nextMode(timer.mode, timer.rounds);
  const rounds = timer.mode === "shortBreak" ? timer.rounds + 1 : timer.rounds;
  return {
    ...readyTimer(timer, mode),
    previousFocusMs: timer.mode === "focus" ? timer.durationMs : timer.previousFocusMs,
    rounds: timer.mode === "longBreak" ? 0 : rounds,
  };
}

function completeTimer(timer: Timer): Timer {
  const next = advanceTimer(timer);
  const announcement = `${modes[timer.mode].label} complete. ${modes[next.mode].label} is ready.`;
  return {
    ...next,
    completions: timer.completions + 1,
    completionMessage: `${announcement} Click OK to start the next timer.`,
    announcement,
  };
}

function updateTimer(timer: Timer, now: number): Timer {
  if (timer.deadline === null) return timer;

  const remainingMs = (timer.deadline - now) * timer.speed;
  return remainingMs > 0 ? { ...timer, remainingMs } : completeTimer(timer);
}

function changeSpeed(timer: Timer, speed: Speed, now: number): Timer {
  if (timer.speed === speed) return timer;

  const updated = updateTimer(timer, now);
  return {
    ...updated,
    speed,
    deadline: updated.deadline === null ? null : now + updated.remainingMs / speed,
  };
}

function playChime(context: AudioContext) {
  const start = context.currentTime;
  [660, 880].forEach((frequency, index) => {
    const onset = start + index * 0.14;
    const end = onset + 0.22;
    const tone = context.createOscillator();
    const volume = context.createGain();
    tone.frequency.value = frequency;
    volume.gain.setValueAtTime(0, onset);
    volume.gain.linearRampToValueAtTime(0.14, onset + 0.015);
    volume.gain.exponentialRampToValueAtTime(0.001, end);
    tone.connect(volume).connect(context.destination);
    tone.start(onset);
    tone.stop(end);
  });
}

function App({ initialDurations }: { initialDurations: TimerDurations }) {
  const [timer, setTimer] = useState<Timer>(() => {
    const durationMs = initialDurations.focus * 60_000;
    return {
      mode: "focus",
      durations: initialDurations,
      durationMs,
      previousFocusMs: 0,
      remainingMs: durationMs,
      deadline: null,
      started: false,
      speed: 1,
      rounds: 0,
      completions: 0,
      completionMessage: null,
      announcement: "",
    };
  });
  const [devMode, setDevMode] = useState(false);
  const [trayControlsReady, setTrayControlsReady] = useState(false);
  const appElement = useRef<HTMLDivElement>(null);
  const audioContext = useRef<AudioContext | null>(null);
  const completionDialog = useRef<HTMLDialogElement>(null);
  const { deadline, mode, remainingMs, rounds, speed, completions, completionMessage } = timer;
  const awaitingConfirmation = completionMessage !== null;
  const isRunning = deadline !== null;
  const totalMs = timer.durationMs;
  const seconds = Math.ceil(remainingMs / 1000);
  const minutesText = String(Math.floor(seconds / 60)).padStart(2, "0");
  const secondsText = String(seconds % 60).padStart(2, "0");
  const progress = 1 - remainingMs / totalMs;
  const action = primaryTimerAction(timer);
  const upcoming = modes[nextMode(mode, rounds)].label;
  const roundsRemaining = roundsPerCycle - rounds;
  const inLongSession = roundsRemaining === 0;
  const breakMode = inLongSession ? "longBreak" : "shortBreak";
  const focusMs = mode === "focus" ? totalMs : timer.previousFocusMs;
  const breakMs = mode === "focus" ? timer.durations[breakMode] * 60_000 : totalMs;
  const elapsedMs = totalMs - remainingMs + (mode === "focus" ? 0 : focusMs);
  const lineProgress = Math.max(0, elapsedMs / (focusMs + breakMs));
  const linePercent = Math.floor(lineProgress * 100);
  const roundsLabel = roundsRemaining === 0
    ? `${roundsPerCycle} sessions complete. Long-break session ${linePercent}% complete.`
    : `${roundsRemaining} ${roundsRemaining === 1 ? "session" : "sessions"} until long break. Current session ${linePercent}% complete.`;

  useEffect(() => {
    return watchTimerDurations((durations) => {
      setTimer((current) => {
        const updated = { ...current, durations };
        return current.started ? updated : readyTimer(updated);
      });
    });
  }, []);

  useEffect(() => {
    if (!trayControlsReady) return;
    invoke("set_tray_countdown", {
      time: `${minutesText}:${secondsText}`,
      primaryAction: action,
      controlsEnabled: !awaitingConfirmation,
    })
      .catch((error) => console.error("Could not update the tray countdown", error));
  }, [action, awaitingConfirmation, minutesText, secondsText, trayControlsReady]);

  useEffect(() => {
    if (!trayControlsReady || !appElement.current) return;
    const accent = getComputedStyle(appElement.current).getPropertyValue("--accent").trim();
    const channels = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(accent);
    if (!channels) return;
    const color = channels.slice(1).map((channel) => Number.parseInt(channel, 16));
    invoke("set_tray_icon_color", { color })
      .catch((error) => console.error("Could not update the tray icon color", error));
  }, [mode, trayControlsReady]);

  const onTrayTimerAction = useEffectEvent((action: TimerAction) => handleTimerAction(action));

  useEffect(() => {
    if (!isTauri()) return;

    let disposed = false;
    const listener = listen<TimerAction>("tray-timer-action", ({ payload }) => {
      if (!disposed) onTrayTimerAction(payload);
    });
    listener.then(() => {
      if (!disposed) setTrayControlsReady(true);
    }, (error) => console.error("Could not connect the tray timer controls", error));
    return () => {
      disposed = true;
      void listener.then((unlisten) => unlisten(), () => {});
    };
  }, []);

  useEffect(() => {
    if (!isTauri()) return;

    let disposed = false;
    let receivedEvent = false;
    let unlisten: UnlistenFn | undefined;

    function applyDevMode(enabled: boolean) {
      if (disposed) return;
      setDevMode(enabled);
      if (!enabled) {
        const now = Date.now();
        setTimer((current) => changeSpeed(current, 1, now));
      }
    }

    async function connect() {
      const stop = await listen<boolean>("dev-mode-changed", ({ payload }) => {
        receivedEvent = true;
        applyDevMode(payload);
      });
      if (disposed) {
        stop();
        return;
      }
      unlisten = stop;
      const enabled = await invoke<boolean>("get_dev_mode");
      if (!receivedEvent) applyDevMode(enabled);
    }

    connect().catch((error) => console.error("Could not connect to Dev Mode", error));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (deadline === null) return;

    function syncTimer() {
      const now = Date.now();
      setTimer((current) =>
        current.deadline === deadline ? updateTimer(current, now) : current,
      );
    }

    const interval = window.setInterval(syncTimer, 150);
    document.addEventListener("visibilitychange", syncTimer);

    return () => {
      window.clearInterval(interval);
      document.removeEventListener("visibilitychange", syncTimer);
    };
  }, [deadline]);

  useEffect(() => {
    if (completions === 0) return;

    const context = audioContext.current;
    if (context?.state === "running") playChime(context);
    if (isTauri()) {
      invoke("show_timer_on_completion")
        .catch((error) => console.error("Could not show the timer window", error));
    }
  }, [completions]);

  useEffect(() => {
    if (awaitingConfirmation) completionDialog.current?.showModal();
  }, [awaitingConfirmation]);

  function confirmCompletion() {
    const now = Date.now();
    setTimer((current) => {
      if (current.completionMessage === null) return current;
      return {
        ...current,
        completionMessage: null,
        deadline: now + current.remainingMs / current.speed,
        started: true,
        announcement: `${modes[current.mode].label} started.`,
      };
    });
  }

  useEffect(() => () => {
    const context = audioContext.current;
    audioContext.current = null;
    if (context && context.state !== "closed") void context.close();
  }, []);

  function prepareAudio() {
    // Browsers require a user gesture before audio can play later at expiry.
    if (typeof AudioContext === "undefined") return;
    const context = audioContext.current ?? new AudioContext();
    audioContext.current = context;
    if (context.state !== "running") {
      void context.resume().catch((error) => console.error("Could not enable timer audio", error));
    }
  }

  function handleTimerAction(request: TimerAction) {
    if (request === "Start" || request === "Resume" || request === "Skip") prepareAudio();
    const now = Date.now();
    setTimer((current) => {
      const updated = updateTimer(current, now);
      if (updated.completionMessage !== null) return updated;
      if (request === "Reset") {
        return readyTimer(updated);
      }
      if (request === "Skip") {
        const next = advanceTimer(updated);
        return {
          ...next,
          deadline: now + next.remainingMs / next.speed,
          started: true,
          announcement: `${modes[next.mode].label} started.`,
        };
      }
      if (request !== primaryTimerAction(updated)) return updated;
      if (request === "Pause") return { ...updated, deadline: null };

      return { ...updated, deadline: now + updated.remainingMs / updated.speed, started: true, announcement: "" };
    });
  }

  function cycleSpeed({ ctrlKey }: MouseEvent<HTMLButtonElement>) {
    const now = Date.now();
    setTimer((current) => {
      const nextIndex = ctrlKey ? 0 : (speeds.indexOf(current.speed) + 1) % speeds.length;
      const nextSpeed = speeds[nextIndex];
      return changeSpeed(current, nextSpeed, now);
    });
  }

  function subtractMinute() {
    const now = Date.now();
    setTimer((current) => {
      const updated = updateTimer(current, now);
      if (!updated.started || updated.completionMessage !== null) return updated;

      const remainingMs = updated.remainingMs - 60_000;
      if (remainingMs <= 0) return completeTimer(updated);

      return {
        ...updated,
        remainingMs,
        deadline: updated.deadline === null ? null : now + remainingMs / updated.speed,
      };
    });
  }

  return (
    <div className="app" data-mode={mode} ref={appElement}>
      <main className="timer-panel" aria-label="Pomodoro timer">
        <div className="dial" style={{ "--progress": `${progress}turn` } as CSSProperties}>
          <div className="dial-face">
            <div className="dial-mode">{modes[mode].label}</div>
            <div className="time" role="timer" aria-label={`${minutesText}:${secondsText} remaining`}>
              <span aria-hidden="true">{minutesText}<span className="time-colon">:</span>{secondsText}</span>
            </div>
            <div className="dial-next">Next <span>{upcoming}</span></div>
          </div>
        </div>

        <div className="actions">
          <button className="primary-button" type="button" disabled={awaitingConfirmation} onClick={() => handleTimerAction(action)}>
            <span className={isRunning ? "pause-icon" : "play-icon"} aria-hidden="true" />
            {action}
          </button>
          <button
            className="secondary-button"
            type="button"
            onClick={() => handleTimerAction("Reset")}
            disabled={awaitingConfirmation || !timer.started}
          >
            Reset
          </button>
          <button className="secondary-button" type="button" disabled={awaitingConfirmation} onClick={() => handleTimerAction("Skip")}>
            Skip
          </button>
        </div>

        <div
          className="round-marks"
          style={{ "--active-session-fill": `${Math.max(0, progress) * 100}%` } as CSSProperties}
          role="progressbar"
          aria-label="Session progress"
          aria-valuemin={0}
          aria-valuemax={roundsPerCycle + 1}
          aria-valuenow={rounds + linePercent / 100}
          aria-valuetext={roundsLabel}
        >
          <div className="short-session-marks">
            {Array.from({ length: roundsPerCycle }, (_, index) => (
              <span
                className="session-mark"
                key={index}
                data-completed={index < rounds}
                data-active={index === rounds}
              />
            ))}
          </div>
          <span className="session-mark long-session-mark" data-active={inLongSession} />
        </div>

        <div className="visually-hidden" role="status">{timer.announcement}</div>
      </main>
      {awaitingConfirmation && (
        <dialog
          ref={completionDialog}
          className="completion-dialog"
          aria-labelledby="completion-title"
          aria-describedby="completion-message"
          onCancel={(event) => event.preventDefault()}
        >
          <h2 id="completion-title">Timer complete</h2>
          <p id="completion-message">{completionMessage}</p>
          <button className="primary-button" type="button" onClick={confirmCompletion}>OK</button>
        </dialog>
      )}
      {devMode && (
        <footer className="dev-footer" aria-label="Dev Mode">
          <button
            className="secondary-button"
            type="button"
            onClick={cycleSpeed}
            aria-label={`Timer speed ${speed}×. Click to change speed. Ctrl-click to reset.`}
            title="Click to change speed. Ctrl-click to reset."
          >
            {speed}×
          </button>
          <button
            className="secondary-button"
            type="button"
            disabled={!timer.started || awaitingConfirmation}
            onClick={subtractMinute}
          >
            -1 min
          </button>
        </footer>
      )}
    </div>
  );
}

export default App;
