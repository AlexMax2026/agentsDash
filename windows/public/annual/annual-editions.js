"use strict";
const AnnualEditions = (() => {
  const repo = "https://github.com/AlexMax2026/agentsDash";
  // Static QR for the distribution repository, generated with python-qrcode (ECC M).
  // Each integer is one row without the four-module quiet zone.
  const matrix = [0x1fcf2a7f,0x1042b941,0x17454d5d,0x1741fe5d,0x1744fc5d,
    0x1059a741,0x1fd5557f,0x10d00,0x12dbf2a0,0x16259949,
    0xcd7d69e,0x1636b716,0x4c099cb,0x13b84580,0xfa8d7f,
    0x1facd9ca,0x10480d22,0xd2355e9,0x11774cb3,0x42039b3,
    0x16e417f4,0x1e1f17,0x1fcf1552,0x1054511c,0x174c3df0,
    0x17509f7e,0x174e971d,0x10441b92,0x1fd61dfa];
  function imprint(c) {
    const n = matrix.length, unit = 3, side = (n+8)*unit;
    const x = 499, y = 23;
    c.fillStyle = "#fff";
    c.fillRect(x,y,side,side);
    c.fillStyle = "#071521";
    matrix.forEach((bits,row) => {
      for (let i=0;i<n;i++) if (bits >>> (n-1-i) & 1)
        c.fillRect(x+(4+i)*unit,y+(4+row)*unit,unit,unit);
    });

  }

  function orbit(c,d) {
    const random = AnnualArt.seeded(d.year);
    const tau = 2*Math.PI;
    const radial = (x,y,r,colors) => {
      const g = c.createRadialGradient(x,y,0,x,y,r);
      colors.forEach(([at,color])=>g.addColorStop(at,color));
      return g;
    };
    c.fillStyle = radial(674,165,440,[[0,"#677bff"],[.35,"#31247d"],[.68,"#111942"],[1,"#0b1025"]]);
    c.fillRect(0,0,900,354);
    for (let i=0;i<880;i++) {
      const x = random()*590+310, y = random()*354, size = .3+random()**4*1.6;
      c.fillStyle = random()<.58 ? "#86d9ff99" : "#dedfffc0";
      c.fillRect(x,y,size,size);
      if (i%76===0) {
        c.fillStyle = "#e0ffff";
        c.fillRect(x-4,y,9,.85); c.fillRect(x,y-4,.85,9);
      }
    }
    c.translate(671,171); c.rotate(-.38);
    const active = d.dates.filter(day=>day.sessions);
    const high = Math.max(1,...active.map(day=>day.tokens));
    function rings(front) {
      for (let i=0;i<64;i++) {
        const r = 133+i*1.72;
        c.beginPath();
        c.ellipse(0,0,r,r*.303,0,front?0:Math.PI,front?Math.PI:tau);
        c.strokeStyle = i%8===0 ? "#aeeeffaf" : i>39 ? "#827eff62" : "#e2baff7f";
        c.lineWidth = i===28?3.5:i%5===0?1.25:.45;
        c.stroke();
      }
      active.forEach((day,i)=>{
        const t = tau*i/active.length;
        if ((t<Math.PI)!==front) return;
        const r = 149+(i%5)*18, size = 1+Math.sqrt(day.tokens/high)*3;
        c.fillStyle = i%7 ? "#c2faff" : "#ffcf87";
        c.beginPath(); c.arc(r*Math.cos(t),r*.303*Math.sin(t),size/2,0,tau); c.fill();
      });
    }
    rings(false);
    c.shadowBlur = 48; c.shadowColor = "#68dfff";
    c.fillStyle = radial(-45,-88,216,[[0,"#bafcff"],[.21,"#638dff"],[.46,"#4643bd"],[.73,"#1a1555"],[.96,"#090822"],[1,"#452f86"]]);
    c.beginPath(); c.arc(0,0,117,0,tau); c.fill();
    c.shadowBlur = 0;
    c.save(); c.clip();
    for (let i=-117;i<117;i+=2.8) {
      c.strokeStyle = i%2<.5?"#98faff38":"#9467ff45"; c.lineWidth = .6;
      c.beginPath(); c.ellipse(0,i,118,Math.sqrt(Math.max(0,117*117-i*i))*.31,0,0,Math.PI); c.stroke();
    }
    c.fillStyle = radial(0,0,117,[[0,"#00000000"],[.94,"#00000000"],[1,"#92eaff87"]]);
    c.fillRect(-118,-118,236,236);
    c.restore();
    rings(true);
    for (const [x,y,r] of [[-134,-135,9],[171,-57,13],[-191,58,5]]) {
      c.fillStyle = radial(x-3,y-r/2,r*1.6,[[0,"#bafcff"],[.47,"#7b7afa"],[1,"#191749"]]);
      c.beginPath(); c.arc(x,y,r,0,tau); c.fill();
    }
  }

  function press(c,d) {
    c.fillStyle = "#f7c444"; c.fillRect(0,0,900,354);
    c.fillStyle = "#f04a21"; c.beginPath(); c.arc(721,175,202,0,Math.PI*2); c.fill();
    // Twelve black ridges, one per month. Their amplitude follows token volume.
    const max = Math.max(1,...d.months.map(m=>m.tokens));
    c.translate(483,0);
    for (let i=0;i<12;i++) {
      const y = 98+i*23, amp = 38+Math.sqrt(d.months[i].tokens/max)*86;
      c.beginPath(); c.moveTo(-26,y+11);
      c.bezierCurveTo(102,y+51,111+i*7,y-amp,243+i*6,y-amp*.55);
      c.bezierCurveTo(345,y-amp*.25,382,y-amp*.35,467,y-amp*1.28);
      c.lineTo(467,y+160); c.lineTo(-26,y+160); c.closePath();
      c.fillStyle = "#18181b"; c.fill();
      c.strokeStyle = i===0?"#18181b":"#f7c444"; c.lineWidth = 2; c.stroke();
    }
    c.fillStyle = "#f7c444"; c.fillRect(-34,0,29,354);
    c.fillStyle = "#19191b";
    for (let i=0;i<16;i++) {
      c.save(); c.translate(87,61); c.rotate(Math.PI*i/8); c.fillRect(-2,5,4,26); c.restore();
    }
  }

  // These slots intentionally contain no scan pattern until download URLs are published.
  function platform(c,x,mac,accent,box,text,tr) {
    box(x,23,111,111,"#ffffff0d",9);
    c.save();
    c.translate(x+55.5,78.5);
    c.strokeStyle=accent; c.lineWidth=2;
    for (let i=0;i<4;i++) {
      c.stroke(new Path2D("M-54 -34 V-46 Q-54 -54 -46 -54 H-34"));
      c.rotate(Math.PI/2);
    }
    c.fillStyle="#fffbed";
    if (mac) {
      c.strokeStyle="#fffbed"; c.lineWidth=3;
      c.beginPath(); c.roundRect(-25,-29,50,33,3); c.stroke();
      c.fill(new Path2D("M-32 8 H32 L27 12 H-27 Z"));
      c.lineWidth=2.5; c.stroke(new Path2D("M-14 -19 L-7 -13 L-14 -7 M-2 -7 H9"));
    } else {
      c.fill(new Path2D("M-21 -25 L-3 -28 V-10 H-21Z M0 -29 L22 -32 V-10 H0Z M-21 -7 H-3 V11 L-21 8Z M0 -7 H22 V15 L0 12Z"));
    }
    text(tr("敬请期待","Coming soon"),0,38,13,620,accent,"center",99);
    c.restore();
  }

  function book(c,p,edition) {
    const orbit=edition==="Orbit", press=edition==="Press", random=AnnualArt.seeded(214);
    c.save(); c.translate(685,341);
    const halo=c.createRadialGradient(0,-55,0,0,-55,212);
    halo.addColorStop(0,p.gold+"60"); halo.addColorStop(.58,p.glow+"18"); halo.addColorStop(1,p.base+"00");
    c.fillStyle=halo; c.fillRect(-224,-175,448,210);
    for(let i=0;i<190;i++) {
      const x=random()*458-229,y=-random()*156;
      const r=random()**4*2+.4;
      c.fillStyle=i%4?p.glow+"94":p.gold;
      c.fillRect(x-r,y,r*2,1); c.fillRect(x,y-r,1,r*2);
    }
    for(const sign of [-1,1]) {
      c.save(); c.scale(sign,1);
      for(let i=0;i<40;i++) {
        const t=i/39;
        const x=197-t*126, y=-24-103*t*t;
        c.beginPath();c.moveTo(0,4);
        c.bezierCurveTo(38-t*34,-57-t*78,131-t*94,7-101*t,x,y);
        c.lineTo(x+1,y+5);
        c.bezierCurveTo(126-t*87,14-t*94,39-t*32,-49-t*80,0,8);
        c.closePath();
        c.fillStyle=press?["#eb592d","#f7c444","#fffbed"][Math.floor(i/9)%3]:i%8===0?p.gold:p.mid;
        c.fill();
        c.lineWidth=press?1.6:.9;
        c.strokeStyle=press?p.base:i%5===0?p.gold:p.glow+"bd"; c.stroke();
      }
      c.restore();
    }
    c.translate(0,-104);
    c.strokeStyle=p.gold; c.lineWidth=1.2;
    for(let i=0;i<18;i++) {
      c.rotate(Math.PI/9); c.beginPath(); c.moveTo(0,22); c.lineTo(0,i%3===0?43:29); c.stroke();
    }
    c.fillStyle=p.gold;c.beginPath(); c.arc(0,0,15,0,Math.PI*2);c.fill();
    if(orbit){c.rotate(-.3);c.beginPath();c.ellipse(0,0,35,7,0,0,2*Math.PI);c.stroke();}
    c.restore();
  }

  function cover(c,d,edition,p,{text,box,tr,font,serif,number,percent}) {
    const orbit=edition==="Orbit", press=edition==="Press", white="#fffbed";
    const tint=press?"#f7c444":p.glow;
    c.save();
    box(0,0,900,364,p.base);
    const g=c.createLinearGradient(0,0,900,364);
    g.addColorStop(0,orbit?"#31247d":press?"#351b15":"#0c514b"); g.addColorStop(1,p.base);
    c.fillStyle=g; c.fillRect(0,0,900,364);
    for(let i=0;i<4;i++) box(44+8*i,60-[14,26,20,34][i],5,[14,26,20,34][i],i===3?p.gold:white,1);
    text("agentsDash",87,60,37,760,white,"left",222,font,-1.3);
    box(316,32,129,30,tint,15);
    text("AFPL v8",380,53,15,780,p.base,"center",114);
    text(tr("AI 编程用量分析  /  macOS + Windows","AI coding analytics  /  macOS + Windows"),44,98,20,600,white,"left",408);
    text(tr("★ 喜欢 agentsDash？欢迎在 GitHub 点个 Star","★ Enjoy agentsDash? Star it on GitHub"),44,127,19,670,p.gold,"left",426);
    text(repo.slice(8)+" ↗",44,154,19,590,tint,"left",406);
    imprint(c);
    platform(c,622,true,tint,box,text,tr); platform(c,745,false,tint,box,text,tr);
    ["GitHub","macOS","Windows"].forEach((name,i)=>text(name,554+i*123,156,15,660,white,"center"));
    box(44,174,812,1,tint+"70");
    book(c,p,edition);
    text(d.year+tr(" 年度开发报告   /   输入量折合","   YEAR IN CODE   /   INPUT EQUIVALENT"),44,211,17,670,tint,"left",414,font,1);
    if (d.books!=null) {
      const books=d.books<1&&d.books>0?"<1":number(Math.round(d.books));
      text(tr("约 "+books+" 本书","≈ "+books+" books"),40,276,60,press?850:670,p.gold,"left",425,press?font:serif,-1.6);
      const museum=(d.books/7000).toLocaleString("en-US",{maximumFractionDigits:2});
      text(tr("相当于约翰·索恩爵士博物馆藏书的 "+museum+" 倍",museum+"× Sir John Soane’s book collection"),44,311,18,580,white,"left",440);
      text(tr("或都柏林圣三一学院图书馆长厅藏书的 "+percent(d.books/200000,1),percent(d.books/200000,1)+" of Trinity College Dublin’s Long Room"),44,340,17,530,tint,"left",440);
    } else {
      text(tr("无法估算书籍数量","Book estimate unavailable"),43,272,36,700,white,"left",414);
      text(tr("缺少输入或缓存读取统计。","Input or cache read counts are missing."),44,315,18,550,tint,"left",429);
    }
    c.restore();
  }

  function ending(c,d,edition,p) {
    c.save(); c.beginPath(); c.rect(0,1684,900,266); c.clip();
    c.translate(225,1684);c.scale(.752,.752);
    if (edition==="Canopy") AnnualArt.tree(c,p,d.dates);
    else if (edition==="Press") press(c,d);
    else orbit(c,d);
    c.restore();
  }
  return {repo,cover,ending};
})();
