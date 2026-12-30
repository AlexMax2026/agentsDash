import { Icon, type IconName } from "../icons";

export function Blank({ icon, title, reason }: { icon: IconName; title: string; reason: string }) {
  return (
    <div className="blank">
      <Icon name={icon} size={27} weight={1.5} className="secondary" />
      <span className="title">{title}</span>
      <span className="hint">{reason}</span>
    </div>
  );
}

export const UnreadIndex = ({ reason }: { reason: string }) => (
  <Blank icon="exclamationmark.triangle" title="Could not read the local index" reason={reason} />
);

/** The first read of a page. Only a slow one shows that it goes on. */
export function FirstRead({ children }: { children: string }) {
  return (
    <div className="blank first-read">
      <span className="spinner large" />
      <span className="secondary">{children}</span>
    </div>
  );
}
