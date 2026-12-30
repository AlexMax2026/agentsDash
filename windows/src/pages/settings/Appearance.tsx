import { memo } from "react";
import { PAGES } from "../../shared/components/Sidebar";
import { Icon } from "../../shared/icons";
import { useApp } from "../../shared/state";

export function Appearance() {
  const { updateView, view: { theme } } = useApp();
  return (
    <div id="appearance-options" role="group" aria-label="Appearance">
      {(["Light", "Dark"] as const).map((mode) => (
        <button key={mode} aria-pressed={theme === mode} onClick={() => updateView({ theme: mode })}>
          <Preview dark={mode === "Dark"} />
          <span className="theme-label">
            <Icon name={mode === "Dark" ? "moon" : "sun.max"} size={16} />
            {mode}
            <span className="radio"><Icon name="checkmark" size={11} weight={2.6} /></span>
          </span>
        </button>
      ))}
    </div>
  );
}

const layers = [
  "M0 0H400V160H0Z",
  "M0 57C123 -25 199 141 400 14V160H0Z",
  "M0 42C139 146 233 -30 400 77V160H0Z",
  "M0 142C90 157 229 15 400 112V160H0Z",
];
const graph = "M12 64L22 58L28 60L39 47L46 52L54 43L62 50L69 48L79 38L85 42L94 33L103 38L111 31L120 34L128 26";

// Both previews are illustrations. Neither reads the current theme or starts a second dashboard.
const Preview = memo(function Preview({ dark }: { dark: boolean }) {
  const id = dark ? "night" : "day";
  const colors = dark
    ? [["#104450","#385b87","#7863ae"],["#31a6a0","#3c67ae","#7663cc"],["#116578","#253f82","#564695"],["#103951","#192c57","#322656"]]
    : [["#a7e7e0","#c9dbfc","#f9cbd6"],["#7dd3df","#a4c0ff","#dfa7ec"],["#53b9c8","#7c9be3","#c488e6"],["#67bbcb","#627ec1","#8d77c9"]];
  const [paper, bar, line, ink, teal, blue, lilac, orange] = dark
    ? ["#1c1d24","#30313a","#363741","#737585","#58e2cb","#8fb9ff","#c5a0ff","#ffa56a"]
    : ["#fafafd","#ededf4","#e0e1ea","#a3a4b5","#169787","#508add","#9560ce","#e58543"];
  const label = dark ? "#ccd1db" : "#525969";
  let y = 15.5;
  return (
    <span className="theme-scene" aria-hidden="true">
      <svg className="wallpaper" viewBox="0 0 400 160" preserveAspectRatio="none">
        <defs>
          {colors.map(([a, b, c], index) => (
            <linearGradient key={index} id={id + index} x2="1" y2=".3">
              <stop stopColor={a} /><stop offset=".55" stopColor={b} /><stop offset="1" stopColor={c} />
            </linearGradient>
          ))}
        </defs>
        {layers.map((d, index) => <path key={index} d={d} fill={`url(#${id}${index})`} />)}
      </svg>
      <svg className="thumbnail" viewBox="0 0 224 117">
        <defs>
          <linearGradient id={id} x2="0" y2="1">
            <stop stopColor={teal} stopOpacity=".35" /><stop offset="1" stopColor={teal} stopOpacity=".02" />
          </linearGradient>
        </defs>
        <rect width="224" height="117" fill={paper} />
        <rect width="44" height="117" fill={dark ? "#26282f" : "#e6e9f0"} />
        <path fill={bar} d="M44 0H224V14H44ZM44 109H224V117H44Z" />
        <path d="M191 7h4m6-2h4v4h-4zM211 5l4 4m0-4-4 4" stroke={ink} fill="none" />
        <rect x="6" y="5.5" width="20" height="3" rx="1.5" fill={label} />
        <g transform="translate(33 4.25)" color={label}><Icon name="sidebar.left" size={5.5} weight={2.2} /></g>
        <rect x="3" y="19.5" width="38" height="7" rx="2" fill={dark ? "#27443f" : "#c7e0df"} />
        {PAGES.map(({ id, title, group, icon }) => {
          if (group) y += 7.5;
          const row = y;
          y += 7.5;
          return (
            <g key={id} transform={`translate(6 ${row})`} color={id === "overview" ? dark ? teal : "#006856" : label}>
              {group && <rect y="-8" width={group.length * 1.7} height="1.5" rx=".75" fill={ink} />}
              <g transform="translate(0 -2.75)"><Icon name={icon} size={5.5} weight={2.2} /></g>
              <rect x="8" y="-1" width={Math.min(title.length * 2, 23)} height="2" rx="1" fill="currentColor" />
            </g>
          );
        })}
        <circle cx="37" cy="30.5" r="1.8" fill={dark ? "#ffd066" : "#b47507"} />
        <path d="M44 0V117M44 14H224M44 109H224" stroke={line} />
        <rect x="51" y="5.5" width="21" height="3" rx="1.5" fill={label} />
        <rect x="84" y="2.5" width="47" height="9" rx="3" fill={dark ? "#212229" : "#d6d9e3"} />
        <rect x="85" y="3.5" width="21" height="7" rx="2.2" fill={dark ? "#505460" : "#fff"} />
        <path d="M90 7h11m11 0h12" stroke={label} strokeWidth="1.8" strokeLinecap="round" />
        <g transform="translate(179 4.25)" color={label}><Icon name="ellipsis" size={5.5} /></g>
        {[teal, blue, lilac, orange].map((color, i) => (
          <g key={color} transform={`translate(${53 + 44 * i} 20)`}>
            <circle r="2.2" fill={color} /><rect x="6" y="-1.4" width="14" height="2.8" rx="1.4" fill={ink} />
            <rect x="23" y="-1.4" width="8" height="2.8" rx="1.4" fill={label} />
          </g>
        ))}
        <svg x="44" y="26" width="180" height="83" viewBox="0 14 224 103">
          <path d="M0 14H224M0 74H224M140 14V117M75 74V117" stroke={line} />
          <path d="M12 25h24m116 0h17M12 84h17m58 0h22m43 0h21" stroke={ink} strokeWidth="3.5" strokeLinecap="round" />
          <path d="M12 38H128M12 51H128M12 64H128" stroke={line} strokeDasharray="2 3" />
          <path d={graph + "V69H12Z"} fill={`url(#${id})`} />
          <path d={graph} stroke={teal} strokeLinejoin="round" strokeWidth="2" fill="none" />
          <g transform="translate(183 48) rotate(-90)" fill="none" strokeWidth="7">
            {[teal, lilac, orange].map((color, i) => (
              <circle key={color} r="15.5" pathLength="100" stroke={color} strokeDasharray={`${[43,29,22][i]} 100`}
                strokeDashoffset={-[0,45,76][i]} />
            ))}
          </g>
          {[10,13,8,17,12,16,22,14,19].map((h,i) => <rect key={i} x={11+6*i} y={113-h} width="4" height={h} rx="1" fill={blue} />)}
          {[lilac,orange,teal].map((color,i) => <rect key={color} x="86" y={92+i*8} width={[42,25,34][i]} height="4" rx="2" fill={color} />)}
          {[15,18,9,12,21,18,19,11,9,14].map((h,i) => <rect key={i} x={152+6*i} y={113-h} width="4" height={h} rx="1" fill={lilac} />)}
        </svg>
        <circle cx="51" cy="113" r="1.5" fill={teal} />
        <path d="M56 113h20m95 0h17m7 0h21" stroke={ink} strokeWidth="2" strokeLinecap="round" />
      </svg>
    </span>
  );
});
