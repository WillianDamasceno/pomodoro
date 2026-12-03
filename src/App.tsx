import { useEffect, useState, type CSSProperties } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import "./App.css";

const modes = {
  focus: { label: "Focus", minutes: 25 },
  shortBreak: { label: "Short break", minutes: 5 },
  longBreak: { label: "Long break", minutes: 15 },
};

type Mode = keyof typeof modes;
const speeds = [1, 2, 4, 8, 16] as const;
type Speed = (typeof speeds)[number];

const modeOrder: Mode[] = ["focus", "shortBreak", "longBreak"];
const roundsPerCycle = 3;

type Timer = {
  mode: Mode;
  remainingMs: number;
  deadline: number | null;
  speed: Speed;
  rounds: number;
  pairedShortBreak: boolean;
  announcement: string;
};

function readyTimer(mode: Mode, speed: Speed = 1, rounds = 0, pairedShortBreak = false): Timer {
  return {
    mode,
    remainingMs: modes[mode].minutes * 60_000,
    deadline: null,
    speed,
    rounds,
    pairedShortBreak,
    announcement: "",
  };
}

function nextMode(mode: Mode, rounds: number): Mode {
  if (mode !== "focus") return "focus";
  return rounds === roundsPerCycle ? "longBreak" : "shortBreak";
}

function advanceTimer(timer: Timer): Timer {
  const mode = nextMode(timer.mode, timer.rounds);
  if (timer.pairedShortBreak) return readyTimer(mode, timer.speed, timer.rounds + 1);
  if (timer.mode === "longBreak" && timer.rounds === roundsPerCycle) {
    return readyTimer(mode, timer.speed);
  }
  return readyTimer(mode, timer.speed, timer.rounds, mode === "shortBreak");
}

function updateTimer(timer: Timer, now: number): Timer {
  if (timer.deadline === null) return timer;

  const remainingMs = (timer.deadline - now) * timer.speed;
  if (remainingMs > 0) return { ...timer, remainingMs };

  const next = advanceTimer(timer);
  return {
    ...next,
    announcement: `${modes[timer.mode].label} complete. ${modes[next.mode].label} is ready.`,
  };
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

function App() {
  const [timer, setTimer] = useState(() => readyTimer("focus"));
  const [devMode, setDevMode] = useState(false);
  const { deadline, mode, remainingMs, rounds, speed } = timer;
  const isRunning = deadline !== null;
  const totalMs = modes[mode].minutes * 60_000;
  const seconds = Math.ceil(remainingMs / 1000);
  const minutesText = String(Math.floor(seconds / 60)).padStart(2, "0");
  const secondsText = String(seconds % 60).padStart(2, "0");
  const progress = 1 - remainingMs / totalMs;
  const action = isRunning ? "Pause" : remainingMs < totalMs ? "Resume" : "Start";
  const upcoming = modes[nextMode(mode, rounds)].label;
  const roundsRemaining = roundsPerCycle - rounds;
  const inLongSession = roundsRemaining === 0 && mode !== "shortBreak";
  const standaloneLongBreak = mode === "longBreak" && roundsRemaining > 0;
  const longSessionMinutes = modes.focus.minutes + modes.longBreak.minutes;
  const elapsedMinutes = progress * modes[mode].minutes
    + (mode === "longBreak" ? modes.focus.minutes : 0);
  const cycleLongSessionProgress = inLongSession ? elapsedMinutes / longSessionMinutes : 0;
  const lineProgress = Math.max(0, standaloneLongBreak ? progress : cycleLongSessionProgress);
  const linePercent = Math.floor(lineProgress * 100);
  const roundsLabel = roundsRemaining === 0
    ? `${roundsPerCycle} sessions complete. Long-break session ${linePercent}% complete.`
    : `${roundsRemaining} ${roundsRemaining === 1 ? "session" : "sessions"} until long break`;
  const progressLabel = standaloneLongBreak
    ? `${roundsLabel}. Standalone long break ${linePercent}% complete.`
    : roundsLabel;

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

  function toggleTimer() {
    const now = Date.now();
    setTimer((current) => {
      if (current.deadline === null) {
        return { ...current, deadline: now + current.remainingMs / current.speed, announcement: "" };
      }

      return { ...updateTimer(current, now), deadline: null };
    });
  }

  function resetTimer() {
    const now = Date.now();
    setTimer((current) => {
      const updated = updateTimer(current, now);
      return {
        ...updated,
        remainingMs: modes[updated.mode].minutes * 60_000,
        deadline: null,
      };
    });
  }

  function skipTimer() {
    const now = Date.now();
    setTimer((current) => {
      const updated = updateTimer(current, now);
      // If the timer just expired, start the step it already advanced to.
      const next = updated.mode === mode ? advanceTimer(updated) : updated;
      return {
        ...next,
        deadline: now + next.remainingMs / next.speed,
        announcement: `${modes[next.mode].label} started.`,
      };
    });
  }

  function selectMode(next: Mode) {
    const now = Date.now();
    setTimer((current) => {
      const updated = updateTimer(current, now);
      if (updated.mode === next) return updated;

      const finishedCycle = updated.mode === "longBreak" && updated.rounds === roundsPerCycle;
      const rounds = finishedCycle ? 0 : updated.rounds;
      return readyTimer(next, updated.speed, rounds);
    });
  }

  function cycleSpeed() {
    const now = Date.now();
    setTimer((current) => {
      const nextIndex = (speeds.indexOf(current.speed) + 1) % speeds.length;
      const nextSpeed = speeds[nextIndex];
      return changeSpeed(current, nextSpeed, now);
    });
  }

  return (
    <div className="app" data-mode={mode}>
      <main className="timer-panel" aria-label="Pomodoro timer">
        <div className="modes" role="group" aria-label="Timer mode">
          {modeOrder.map((option) => (
            <button
              className="mode-button"
              key={option}
              type="button"
              aria-pressed={mode === option}
              onClick={() => selectMode(option)}
            >
              {modes[option].label}
            </button>
          ))}
        </div>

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
          <button className="primary-button" type="button" onClick={toggleTimer}>
            <span className={isRunning ? "pause-icon" : "play-icon"} aria-hidden="true" />
            {action}
          </button>
          <button
            className="secondary-button"
            type="button"
            onClick={resetTimer}
            disabled={!isRunning && remainingMs === totalMs}
          >
            Reset
          </button>
          <button className="secondary-button" type="button" onClick={skipTimer}>
            Skip
          </button>
        </div>

        <div
          className="round-marks"
          role="progressbar"
          aria-label="Session progress"
          aria-valuemin={0}
          aria-valuemax={roundsPerCycle + 1}
          aria-valuenow={rounds + (inLongSession ? linePercent / 100 : 0)}
          aria-valuetext={progressLabel}
        >
          <div className="short-session-marks">
            {Array.from({ length: roundsPerCycle }, (_, index) => (
              <span key={index} data-completed={index < rounds} />
            ))}
          </div>
          <span
            className="long-session-mark"
            style={{ "--long-session-fill": `${lineProgress * 100}%` } as CSSProperties}
          />
        </div>

        <div className="visually-hidden" role="status">{timer.announcement}</div>
      </main>
      {devMode && (
        <footer className="dev-footer" aria-label="Dev Mode">
          <button
            className="secondary-button"
            type="button"
            onClick={cycleSpeed}
            aria-label={`Timer speed ${speed}×. Click to change speed.`}
          >
            {speed}×
          </button>
        </footer>
      )}
    </div>
  );
}

export default App;
