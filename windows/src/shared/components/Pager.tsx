import { number } from "../format";

const PAGE = 60;

export function Pager({ count, offset, onTurn }: { count: number; offset: number; onTurn: (offset: number) => void }) {
  if (count <= PAGE) return null;
  return (
    <div className="pager digits">
      {offset > 0 && <button className="command" onClick={() => onTurn(Math.max(0, offset - PAGE))}>Previous</button>}
      <span>
        {offset + 1} – {Math.min(count, offset + PAGE)} of {number(count)}
      </span>
      {offset + PAGE < count && <button className="command" onClick={() => onTurn(offset + PAGE)}>Next</button>}
    </div>
  );
}

export const lastPage = (count: number) => Math.max(0, Math.ceil(count / PAGE) - 1) * PAGE;
