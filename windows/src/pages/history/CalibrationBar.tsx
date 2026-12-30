import { PageActions } from "../../shared/components/PageActions";
import { CalibrationProgress } from "../../shared/components/Calibration";
import { Caption, Segments, Tag } from "../../shared/components/Controls";
import { HERE } from "../../shared/computers";
import { clockTime, number } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { usePopup } from "../../shared/popup";
import { agentName } from "../../shared/rules";
import { useApp } from "../../shared/state";
import type { Source } from "../../shared/types";

export function CalibrationBar() {
  const { calibrating, calibration, openCalibration, sources: all, filters: { computer }, updateView, view: { calibrated, historySource } } = useApp();
  const { open, setOpen, root } = usePopup("");
  const sources = computer ? all.filter(({ origin }) => computer === HERE ? origin?.here : origin?.id === computer) : all;
  const several = all.some(({ origin }) => origin?.here === false);
  const sum = (count: (source: Source) => number) => sources.reduce((all, source) => all + count(source), 0);
  const total = sum(({ discovered }) => discovered);
  const complete = sum(({ indexed }) => indexed);
  const retained = sum((source) => source.retained);
  const errors = sum(({ failures, skipped, vaultGaps }) => failures + skipped + vaultGaps);
  const scanned = Math.max(...sources.map((source) => source.scanned ?? 0));
  const settled = !calibration && !retained && !errors && complete === total;
  return (
    <div className="bar index-bar digits">
      <div className="index" ref={root}>
        <button className="label" aria-expanded={open} onClick={() => setOpen(!open)}>
          <Icon name="externaldrive" size={15} />
          {several ? "Source coverage" : "Local index"}
          <Icon name="chevron.down" size={11} />
        </button>
        {open && (
          <div className="report-popup coverage">
            <Caption icon="folder" title="Source coverage" />
            {calibration && <CalibrationProgress status={calibration} />}
            {sources.map(({ app, origin, discovered, failures, indexed, skipped, status, vaultGaps }) => (
              <div key={app + origin?.id} className="line" title={several ? origin?.name : undefined}>
                <span className="agent cut">{[several && origin?.name, agentName(app)].filter(Boolean).join(" · ")}</span>
                <span>{number(indexed)} / {number(discovered)}</span>
                <span className="spacer" />
                <span className="hint">{`${failures} failed  ·  ${skipped} skipped`}</span>
                <Tag tint={vaultGaps > 0 ? "var(--gold)" : "var(--aqua)"}>{vaultGaps > 0 ? "Capture gaps" : status}</Tag>
              </div>
            ))}
            <div className="hairline" />
            <span className="hint">
              Counts cover all supported files, including archives. Retained paths are missing from the latest scan.
              Rechecking never adds a second copy of an identified response.
            </span>
          </div>
        )}
      </div>
      {calibration ? (
        <CalibrationProgress status={calibration} />
      ) : (
        <>
          {complete < total && (
            <span className="progress" role="progressbar" aria-label="Indexed files" aria-valuenow={Math.floor((100 * complete) / total)}>
              <i style={{ width: `${(100 * complete) / total}%` }} />
            </span>
          )}
          <span className="hint">{number(complete)} / {number(total)} files indexed</span>
          {retained > 0 && <span className="mauve">{number(retained)} retained</span>}
          {errors > 0 && <span className="gold">Check sources</span>}
        </>
      )}
      <span className="spacer" />
      <PageActions>
        <Segments
          label="Source"
          items={["Activity", "Gateway"]}
          value={historySource}
          onChange={(historySource) => updateView({ historySource })}
        />
      </PageActions>
      {settled && scanned > 0 && <span className="hint">{`Last scan  ${clockTime(scanned)}`}</span>}
      <button
        className={calibrated ? "command" : "command filled attention"}
        title={
          calibrated
            ? "Review source coverage and calibration progress in Settings."
            : "History has not been calibrated yet. Open Settings to review sources and start a check."
        }
        onClick={openCalibration}
      >
        {calibrating ? "View progress" : "View calibration"}
        <Icon name="arrow.up.right" size={12} />
      </button>
    </div>
  );
}
