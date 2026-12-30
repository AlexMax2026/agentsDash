import { useEffect, useState } from "react";
import { controlWindow, followMaximized, isTauri } from "../bridge";
import { Icon } from "../icons";

/** The toolbar is the title bar, so the window has no buttons of its own. */
export function WindowButtons() {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    const following = followMaximized(setMaximized);
    return () => void following.then((stop) => stop());
  }, []);

  if (!isTauri()) return null;
  const size = maximized ? "Restore" : "Maximize";
  return (
    <div className="caption-buttons">
      <button title="Minimize" aria-label="Minimize" onClick={() => controlWindow("minimize")}>
        <Icon name="window.minimize" size={16} weight={1} />
      </button>
      <button title={size} aria-label={size} onClick={() => controlWindow("toggleMaximize")}>
        <Icon name={maximized ? "window.restore" : "window.maximize"} size={16} weight={1} />
      </button>
      <button
        className="close"
        title="Close. Monitoring continues in the system tray."
        aria-label="Close"
        onClick={() => controlWindow("close")}
      >
        <Icon name="window.close" size={16} weight={1} />
      </button>
    </div>
  );
}
