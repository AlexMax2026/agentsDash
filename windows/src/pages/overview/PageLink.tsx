import { Icon } from "../../shared/icons";

export function PageLink({ title, page = title, open }: { title: string; page?: string; open: () => void }) {
  return (
    <button className="page-link" title={"Open " + page} aria-label={"Open " + page} onClick={open}>
      {title}
      <Icon name="arrow.up.right" size={11} weight={2} />
    </button>
  );
}
