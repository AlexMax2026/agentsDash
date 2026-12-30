"use strict";
const AnnualArt = (() => {
  function seeded(seed) {
    return () => {
      seed = seed + 0x6d2b79f5 | 0;
      let t = Math.imul(seed ^ seed >>> 15, 1 | seed);
      t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t;
      return ((t ^ t >>> 14) >>> 0) / 2 ** 32;
    };
  }

  const themes = {
    Canopy:{name:"年轮",base:"#062c2c",mid:"#10504a",glow:"#bce9b7",gold:"#f8cb73",paper:"#f6f4e9",ink:"#112f2e",soft:"#435e5b",
      grid:"#dce4d8",agents:["#006657","#a24416","#4c68ac"],leaf:["#45b2a2","#91d592","#e6e692","#fbc06a"]},
    Orbit:{name:"星轨",base:"#090c21",mid:"#302679",glow:"#8ef4fa",gold:"#f7cb84",paper:"#0c1026",ink:"#f1f3ff",soft:"#b6c5e0",
      grid:"#252d4c",agents:["#75e9ed","#c2a5ff","#ffb37a"]},
    Press:{name:"印刷",base:"#181819",mid:"#3a282a",glow:"#ffdbb9",gold:"#ffb75c",paper:"#f8f4ee",ink:"#1c1a1c",soft:"#5a5251",
      grid:"#e6ddd4",agents:["#b83216","#272325","#226b7e"]}
  };

  function tree(c,p,dates) {
    const random = seeded(1026);
    c.save();
    c.beginPath(); c.rect(0,0,900,354); c.clip();
    const sky = c.createRadialGradient(665,147,20,665,147,355);
    sky.addColorStop(0,p.mid); sky.addColorStop(1,p.base);
    c.fillStyle = sky; c.fillRect(0,0,900,354);
    c.lineCap = "round";
    function line(path,color,w) {
      c.strokeStyle = color; c.lineWidth = w; c.stroke(new Path2D(path));
    }
    for (let i=0;i<580;i++) {
      const x = random()*510+392, y = random()*350;
      c.fillStyle = i%5 ? p.glow+"44" : p.gold+"ae";
      c.beginPath(); c.arc(x,y,random()*1.15,0,2*Math.PI); c.fill();
    }
    for (const r of [153,180,185,219]) {
      c.beginPath(); c.arc(664,194,r,0,2*Math.PI);
      c.setLineDash(r===180 || r===219 ? [1,6] : []);
      c.lineWidth = .75; c.strokeStyle = p.gold+"50"; c.stroke();
    }
    c.setLineDash([]);
    for (let i=0;i<26;i++) {
      line(`M 245 ${383+i} C 470 ${356-i*6} 560 ${288+i*3} 650 ${321+i*2} S 823 ${294-i*3} 940 ${256+i*5}`,p.glow+"35",.9);
    }
    for (const [x,y,r] of [[464,82,6],[827,48,6],[876,162,4],[507,268,5],[748,280,4],[568,36,3]]) {
      c.fillStyle = p.gold;
      c.fill(new Path2D(`M${x} ${y-r*1.45} q0 ${1.45*r} ${r} ${1.45*r} q${-r} 0 ${-r} ${1.45*r} q0 ${-1.45*r} ${-r} ${-1.45*r} q${r} 0 ${r} ${-1.45*r}`));
    }
    // A bundle of individual growth lines forms the trunk. Each month branches
    // once, then splits into stems bearing one leaf per active date.
    const crown = [[503,208],[509,147],[548,93],[610,64],[675,55],[746,72],
      [805,112],[830,173],[800,220],[726,162],[655,123],[582,172]];
    for (let i=0;i<44;i++) {
      const d = i/43-.5;
      line(`M${660+d*178} 331 Q${660+d*15} 322 ${662+d*25} 280 C${667+d*26} 230 ${617+d*10} 214 ${660+d*5} 144`,
        i%3 ? p.gold+"97" : p.glow+"9c",.9);
    }
    const max = Math.max(1,...dates.map(d=>d.tokens));
    crown.forEach(([x,y],month) => {
      const active = dates.filter(d=>d.sessions && d.date.getMonth()===month);
      if (!active.length) return;
      const left = x<650, base = y>190 ? 289 : y>125 ? 250 : 212;
      const root = base===289 ? 662 : base===250 ? 656 : 646;
      const stem = (dx,dy,shift) => `M${root+shift} ${base} C${root+shift} ${base-50} ${x+(left?38:-38)+shift} ${y+88} ${dx} ${dy}`;
      for (let j=-2;j<=2;j++) line(stem(x,y+7,j*1.6),j%2 ? p.gold+"ba" : p.glow+"aa",1.05);
      const tilt = (x-665)*.004;
      for (let k=0;k<6;k++) {
        const angle = tilt-1.8+k*.72, length = 39+random()*18;
        const sx = x-Math.sin(tilt)*14, sy = y+24;
        const dx = Math.sin(angle), dy = -Math.cos(angle);
        const ex = x+dx*length, ey = y+dy*length*.75;
        line(`M${sx} ${sy} Q${x} ${y+5} ${ex} ${ey}`,p.gold+"a8",1);
        for (let n=k;n<active.length;n+=6) {
          const d = active[n], f = .26+.14*Math.floor(n/6)+random()*.07;
          const bx = sx*(1-f)**2+2*x*(1-f)*f+ex*f*f;
          const by = sy*(1-f)**2+2*(y+5)*(1-f)*f+ey*f*f;
          const size = 10+Math.sqrt(d.tokens/max)*13+random()*5;
          c.save(); c.translate(bx,by);
          c.rotate(angle + (Math.floor(n/6)%2 ? -.85 : .85)+random()*.4-.2);
          c.scale(size/20,size/20);
          c.fillStyle = p.leaf[Math.min(3,Math.floor(Math.sqrt(d.tokens/max)*3+random()))];
          c.fill(new Path2D("M0 0 Q-10 -9 0 -21 Q10 -9 0 0"));
          line("M0 0 L0 -14",p.base+"87",.83);
          c.restore();
        }
      }
    });
    c.restore();
  }

  // Checked against History in both native palettes by the design tests.
  const heat = {
  haiku: ["#4b3e24", "#73613b", "#9f8653", "#c3a467", "#e6c27b", "#f3dfb9"],
  sonnet: ["#593710", "#88561e", "#bb782c", "#e59439", "#f8b97b", "#fbdbbd"],
  opus: ["#6d2600", "#a53e00", "#e05700", "#ff7e45", "#ffb293", "#ffd8c8"],
  fable: ["#7b0020", "#ba0035", "#f13654", "#ff7881", "#ffafb0", "#ffd6d6"],
  mythos: ["#760044", "#b30069", "#e63890", "#ff6eaf", "#ffaacb", "#ffd4e3"],
  luna: ["#294830", "#426f4c", "#5d996a", "#73bc83", "#8bde9d", "#b8f2c3"],
  codex: ["#134c2d", "#237548", "#33a064", "#41c57c", "#4ee893", "#96fbbb"],
  gpt: ["#2b4546", "#466b6c", "#619395", "#79b5b7", "#8fd6d8", "#b1eff0"],
  sol: ["#004b40", "#007463", "#00a089", "#00c4a9", "#00e7c7", "#65ffe1"],
  astra: ["#004661", "#006c94", "#0095ca", "#00b7f8", "#80d3ff", "#c0e8ff"],
  flashLite: ["#2a4259", "#436788", "#5f8eba", "#84add5", "#b1cbe4", "#d6e3f0"],
  flash: ["#113d7e", "#1f5fbe", "#4587ed", "#7baaf2", "#acc9f6", "#d3e2fa"],
  pro: ["#480b9e", "#6a3ccf", "#8e69fa", "#aa97fc", "#c7befd", "#e1ddfe"],
  ultra: ["#5d0087", "#8927be", "#b156ea", "#cc82ff", "#deb3ff", "#edd7ff"],
  olive: ["#374619", "#576c2c", "#79953f", "#95b74f", "#b0d95e", "#c8f472"],
  lemon: ["#454112", "#6b6621", "#938d31", "#b5ad3e", "#d6cc4a", "#f2e755"],
  orchid: ["#5b285e", "#89438d", "#b26ab6", "#d489d8", "#e8b2ea", "#f3d7f4"],
  slate: ["#303b6e", "#525f95", "#7886ba", "#9ca7cc", "#bfc7de", "#dde1ed"],
  neutral: ["#3c3f49", "#5f636e", "#858993", "#a6a8b0", "#c5c7cc", "#e0e1e4"],
  work: ["#3f2b66", "#5f4496", "#8261c4", "#a581ea", "#c9a9ff", "#e6d8ff"]
  };
  const accents = {
    opus:["#FF8549","#BB420C"],
    codex:["#65E9A8","#007248"],
    flash:["#82B3FF","#2F61B8"],
    neutral:["#C2C2CC","#505260"],
  };
  return {tree,heat,accents,themes,seeded};
})();
