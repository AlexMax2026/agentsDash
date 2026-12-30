import { Icon } from "../icons";

/**
 * Above a page that shows no report, or not yet the one the user asked for. A quick answer comes before it shows. While
 * the right report is on screen, the footer tells of a failed refresh.
 */
export function ReportStatus({ report, previous, failed }: { report: string; previous: boolean; failed: boolean }) {
  if (!previous && !failed) return null;
  return (
    <div className="report-status" role="status">
      {previous && (
        <span className="label gold">
          <Icon name="clock" size={14} />
          Showing previous results
        </span>
      )}
      {failed && <span className="cut danger">Could not read {report}. Try Refresh.</span>}
    </div>
  );
}
