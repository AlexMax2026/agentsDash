import { countLabel, number } from "../format";
import { Icon } from "../icons";
import { agentName } from "../rules";
import type { Calibration } from "../types";

export function CalibrationProgress({ status, compact = false }: { status: Calibration; compact?: boolean }) {
  const { app, changed, checked, failures, found, phase } = status;
  const files = `${number(checked)} / ${number(found)} files`;
  const percent = found ? Math.min(100, Math.round((100 * checked) / found)) : 0;
  const warning = <Icon name="exclamationmark.triangle.fill" size={14} className="gold" />;
  const unchanged = found === 1 ? "1 file unchanged" : `All ${number(found)} files unchanged`;
  return (
    <span
      className="calibration digits"
      role="status"
      title="This pass checks all supported files. Unchanged files count as checked once discovery finishes."
    >
      {(phase === "queued" || phase === "discovering") && (
        <>
          <span className="spinner" />
          {phase === "queued" ? "Starting calibration…" : "Finding files…"}
          {found > 0 && <span className="secondary">{number(found)} found</span>}
        </>
      )}
      {phase === "indexing" && (
        <>
          {!compact && <b>{app ? agentName(app) : "Indexing"}</b>}
          <span className="progress" role="progressbar" aria-label="Calibrating history" aria-valuenow={percent}>
            <i style={{ width: `${percent}%` }} />
          </span>
          <strong className="aqua">{percent}%</strong>
          {!compact && <span className="secondary">{files}</span>}
        </>
      )}
      {phase === "complete" && (
        <>
          {failures ? warning : <Icon name="checkmark" size={14} weight={2} className="aqua" />}
          {failures ? "Finished with " + countLabel(failures, "error") : found ? "Calibration complete" : "No files found"}
          {!compact && found > 0 && <span className="secondary">{changed || failures ? files : unchanged}</span>}
        </>
      )}
      {phase === "interrupted" && (
        <>
          {warning}
          Calibration interrupted
          {!compact && found > 0 && <span className="secondary">{files}</span>}
        </>
      )}
    </span>
  );
}
