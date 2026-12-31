"use strict";
const AnnualEditions = (() => {
  const repo = "https://github.com/AlexMax2026/agentsDash";
  // One hexadecimal number per row, without the quiet zone. Regenerate with python-qrcode 8.2 (ECC M):
  // qr = qrcode.QRCode(border=0, mask_pattern=7 if url == repo else None)
  // qr.add_data(url)
  // print(",".join(hex(int("".join(str(int(bit)) for bit in row), 2)) for row in qr.get_matrix()))
  const githubQR = [0x1fcf2a7f,0x1042b941,0x17454d5d,0x1741fe5d,0x1744fc5d,
    0x1059a741,0x1fd5557f,0x10d00,0x12dbf2a0,0x16259949,
    0xcd7d69e,0x1636b716,0x4c099cb,0x13b84580,0xfa8d7f,
    0x1facd9ca,0x10480d22,0xd2355e9,0x11774cb3,0x42039b3,
    0x16e417f4,0x1e1f17,0x1fcf1552,0x1054511c,0x174c3df0,
    0x17509f7e,0x174e971d,0x10441b92,0x1fd61dfa];
  // https://alexmax2026.github.io/agentsDash/#mac-card
  const macEnQR = [0x1fce8fa7f,0x1046f9041,0x175f9fc5d,0x175c5135d,0x1756aca5d,
    0x1059f5841,0x1fd55557f,0x1960d00,0x17c3e857c,0xf291366d,
    0x9f434d16,0xca663dde,0x1ac50679a,0x4837124b,0xae9828c2,
    0x13bdd78ec,0x5d4a2b9,0x1235ee6d,0xf5828076,0x1aa85fc3f,
    0xb411053a,0x1085aca4d,0x10c1b4026,0x161d65b8d,0x167ce91f8,
    0x1d42d15,0x1fc9a4b56,0x105402f1e,0x1755e45f8,0x1757b3d97,
    0x175400a68,0x1045528dc,0x1fd2c91e6];
  // https://alexmax2026.github.io/agentsDash/#windows-card
  const windowsEnQR = [0x1fdf64a7f,0x10441ec41,0x17448bf5d,0x17574505d,0x17544c25d,
    0x105916041,0x1fd55557f,0x117ca00,0x11760bff9,0x1abcf068e,
    0x12ee2ca0a,0x19b77bec2,0x15f9e5f79,0x1dab14aa8,0x3f71dfde,
    0x1a238adf0,0xdd92b85a,0xa0ffde8e,0x5cdf436a,0x189c43b23,
    0x1b56b3cd9,0x12290c6ae,0x7662973a,0x6ac79c91,0x1f54489f9,
    0x1aa1516,0x1fdc3815a,0x104e1e912,0x175dc7dfb,0x174611574,
    0x1747ddd74,0x10418efc0,0x1fd3ea905];
  // https://alexmax2026.github.io/agentsDash/?lang=zh#mac-card
  const macZhQR = [0x1fce8727f,0x1045fd441,0x17579385d,0x175d5c75d,0x1755afa5d,
    0x1054f5841,0x1fd55557f,0x1960d00,0x17cbe857c,0x1a171be6d,
    0xc7e30516,0x1b8563dde,0x11e80a39a,0x11927764b,0x10fc419c2,
    0x321158ec,0xe40ca2b9,0x1d9a1666d,0x4eacc76,0xf1d53c3f,
    0x7678853a,0x1a12afe4d,0x16dae5026,0x10acf6a8d,0x17c6e93f9,
    0x1c42515,0x1fc224356,0x105442b1e,0x1756285f8,0x175c12997,
    0x1756e0a68,0x104980adc,0x1fda2b1e6];
  // https://alexmax2026.github.io/agentsDash/?lang=zh#windows-card
  const windowsZhQR = [0x1fd9d447f,0x10535ac41,0x175b85c5d,0x1748a9b5d,0x175dd685d,
    0x1043cd641,0x1fd55557f,0xd83500,0x13f078197,0x17ae6221c,
    0xb753975f,0x1c9d1f3e6,0xfd2d1541,0x21f74ea8,0x54263d50,
    0x18073649d,0xd6c210f0,0xb08e6855,0xe6eb3aad,0x1b92f04dc,
    0x9751b1a8,0x118caa23c,0x10793c26f,0x1207ce4b5,0x1d62525f0,
    0x13a1d16,0x1fd43a754,0x1059b371f,0x1755e17f1,0x175d7a7af,
    0x1745ebcb3,0x1040a323f,0x1fd779574];

  function imprint(c,x,matrix) {
    // Size in export pixels first so every module is sharp at 2×, with at least four clear modules per side.
    const side = 111, n = matrix.length, pixels = Math.floor(side*2/(n+8));
    const unit = pixels/2, inset = Math.floor((side*2-n*pixels)/2)/2;
    c.fillStyle = "#fff";
    c.fillRect(x,23,side,side);
    c.fillStyle = "#071521";
    matrix.forEach((bits,row) => {
      // The platform codes are 33 modules wide, beyond JavaScript's 32-bit shifts.
      const line = bits.toString(2).padStart(n,"0");
      for (let i=0;i<n;i++) if (line[i]==="1")
        c.fillRect(x+inset+i*unit,23+inset+row*unit,unit,unit);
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
    imprint(c,499,githubQR);
    imprint(c,622,tr(macZhQR,macEnQR));
    imprint(c,745,tr(windowsZhQR,windowsEnQR));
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
