"use strict";
const AnnualPoster = (() => {
  const number = n => n == null ? "—" : n.toLocaleString("en-US");
  const compact = (n,digits=3) => n == null ? "—" : n.toLocaleString("en-US",{notation:"compact",maximumSignificantDigits:digits});
  const percent = (v,digits) => Number.isFinite(v) ? (v*100).toFixed(digits)+"%" : "—";
  const bytes = n => {
    if (n == null) return "—";
    const step = n>=1e9?3:n>=1e6?2:n>=1e3?1:0;
    return (n/1000**step).toLocaleString("en-US",{maximumFractionDigits:1})+" "+["B","kB","MB","GB"][step];
  };
  const agentName = name => name==="agy" ? "Antigravity" : name;
  const sum = a => a.reduce((s,v) => s+v,0);
  const peak = a => a.indexOf(Math.max(...a));
  const hour = h => String(h%24).padStart(2,"0")+":00";
  const days = ["Mon","Tue","Wed","Thu","Fri","Sat","Sun"];
  const months = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");

  function paint(canvas,d,{zh,edition,names}) {
    const c = canvas.getContext("2d"), p = AnnualArt.themes[edition];
    const orbit = edition==="Orbit", press = edition==="Press";
    const tr = (a,b) => zh ? a : b;
    const areas = [], transcript = [];
    const font = 'system-ui, "PingFang SC", "Microsoft YaHei", sans-serif';
    const serif = 'Georgia, "Songti SC", "SimSun", serif';
    const white = "#fffbed", {ink,soft,paper,grid,gold,glow} = p;
    const [accent,rust] = p.agents;
    const total = d.totals;
    const sorted = list => [...list].sort((a,b) => b.tokens-a.tokens);
    const apps = sorted(d.apps), models = sorted(d.models), projects = sorted(d.projects);
    const modelCount = total.models ?? models.length;
    const tint=tone=>AnnualArt.accents[tone]?.[orbit?0:1] || soft;
    const color=app=>tint(d.cumulative.series.find(row=>row.name===app)?.tone);
    const month = i => tr((i+1)+"月",months[i]);
    const weekday = i => tr("周"+"一二三四五六日"[i],days[i]);
    const date = day => tr(day.date.getMonth()+1+"月"+day.date.getDate()+"日",months[day.date.getMonth()]+" "+day.date.getDate());
    const duration = minutes => tr(Math.floor(minutes/60)+" 小时 "+minutes%60+" 分",Math.floor(minutes/60)+"h "+minutes%60+"m");
    let offset = 0, section = 0;
    const hit = (x,y,w,h,text) => areas.push({x,y:y+offset,w,h,text});

    function text(str,x,y,size=18,weight=500,fill=ink,align="left",limit=900,family=font,tracking=0) {
      c.font = `${weight} ${size}px ${family}`;
      c.letterSpacing = tracking+"px";
      c.fillStyle = fill;
      c.textAlign = align;
      c.fillText(str,x,y,limit);
      transcript.push(str);
    }
    function box(x,y,w,h,fill,r=0) {
      c.fillStyle = fill;
      c.beginPath(); c.roundRect(x,y,w,h,press?0:r); c.fill();
    }
    function dot(x,y,r,fill) {
      c.fillStyle = fill;
      c.beginPath(); c.arc(x,y,r,0,2*Math.PI); c.fill();
    }
    function heading(title,y,side,right=856) {
      if (press) box(44,y-22,32,26,ink);
      text("0"+section,press?49:44,y-(press?3:0),18,730,press?paper:accent);
      text(title,press?88:82,y,press?27:25,press?820:720,ink,"left",386);
      text(side,right,y-1,16,550,soft,"right",375);
    }
    function rule(y) {
      if (!orbit) box(44,y,812,press?2.5:1.5,press?ink:ink+"34");
    }

    const heat = (tone,level) => !level ? (orbit?"#2f2e36":"#e5e4eb")
      : (AnnualArt.heat[tone] || AnnualArt.heat.neutral)[orbit ? level-1 : 6-level];
    const tones = new Map();
    for (const series of d.chart.series)
      for (const [index] of series.versions) tones.set(index,series.tone);

    function cover() {
      AnnualEditions.cover(c,d,edition,p,{text,box,tr,font,serif,number,percent});
      const columns=[
        [compact(d.tokens,4),"TOKENS",compact(total.input,4),tr("输入 Token","Input tokens")],
        [number(d.days),tr("活跃天数","Active days"),compact(total.output,4),tr("输出 Token","Output tokens")],
        [number(Math.floor(total.minutes/60)),tr("活跃时长（小时）","Active hours"),
          total.cached==null?"—":percent(total.cached/total.input,1),tr("缓存命中率","Cache hit rate")],
        [number(d.sessions),tr("开发会话","Sessions"),compact(total.responses,4),tr("模型回复","Responses")],
        [number(modelCount),tr("使用模型","Models used"),compact(total.tools,4),tr("工具调用","Tool calls")]
      ];
      const width=834/columns.length;
      columns.forEach(([value,label,detail,caption],i)=>{
        const x=44+i*width;
        if(i) box(x-18,383,1.5,110,grid);
        text(value,x,408,32,720,i?ink:accent,"left",134,font,-.8);
        text(label,x,432,16,550,soft,"left",136);
        text(detail,x,471,23,670,ink,"left",134);
        text(caption,x,493,16,550,soft,"left",136);
      });
      hit(44,380,width,57,number(d.tokens)+" tokens");
      hit(44+2*width,380,width,57,duration(total.minutes));
      hit(44,442,2*width,56,tr("记录内容  ","Logged content   ")+bytes(total.bytes)+"    ↑ "+bytes(total.sent)+"    ↓ "+bytes(total.received));
      hit(44+2*width,442,width,56,tr("缓存读取  ","Cache reads  ")+number(total.cached)+"   ·   "+tr("写入  ","Writes  ")+number(total.written));
      rule(510);
    }

    function yearGrid() {
      const first=(d.dates[0].date.getDay()+6)%7, step=774/Math.ceil((d.dates.length+first)/7);
      const {levels,leaders,names,series}=d.chart;
      const scope=tr(d.devices+" 台设备",d.devices+(d.devices===1?" device":" devices"));
      heading(tr("一年的足迹","A year of activity"),524,scope+"   ·   "+tr("每日 Token 最多的模型","Top model by daily tokens"));
      const highest=series.slice().sort((a,b)=>b.days-a.days);
      const legend=highest.length>8 ? highest.slice(0,7) : highest;
      legend.forEach(({tone,days,name},i)=>{
        const x=44+i*103;
        box(x,547,12,12,heat(tone,4),3);
        const label=name ? name[0].toUpperCase()+name.slice(1) : tr("未知","Unknown");
        text(label,x+17,558,15,660,ink,"left",76);
        hit(x,537,99,26,label+" · "+days+tr(" 天领先"," leading days"));
      });
      if(highest.length>8) text("+"+(highest.length-7),856,558,15,600,soft,"right");
      for(let row=0;row<7;row+=2) text(weekday(row),44,617+row*15,14,540,soft);
      d.dates.forEach((day,i)=>{
        const x=82+Math.floor((first+i)/7)*step, y=605+((first+i)%7)*15;
        if (day.date.getDate()===1) text(month(day.date.getMonth()),x,593,15,600,soft);
        if(i>d.last) return;
        const ids=leaders[i] || [], width=step-1.7, height=13.4;
        const paints=ids.map(id=>heat(tones.get(id),levels[i]));
        c.save();
        c.beginPath();
        if(orbit) c.arc(x+width/2,y+height/2,width/2,0,2*Math.PI);
        else c.roundRect(x,y,width,height,press?0:2.8);
        c.clip();
        c.fillStyle=paints[0] || heat("neutral",levels[i]);c.fillRect(x,y,width,height);
        paints.forEach((color,j)=>{
          if(j) {c.fillStyle=color;c.fillRect(x,y+height*j/paints.length,width,height/paints.length+.5);}
        });
        // A thin edge keeps low-volume days distinct from empty cells on paper.
        if(levels[i]===1 || levels[i]===2) {
          c.strokeStyle=heat(tones.get(ids[0]),4);c.lineWidth=1.9;c.stroke();
        }
        if(!levels[i] && day.sessions) dot(x+width/2,y+height/2,3,accent);
        c.restore();
        const lead=ids.map(id=>names[id]||tr("未标明","Unknown")).join(" + ");
        hit(x,y,step,15,date(day)+" · "+weekday((first+i)%7)+(lead?"\n"+lead:"")+"\n"+
          number(day.tokens)+" tokens  ·  "+tr(day.sessions+" 次会话  ·  "+day.models+" 个模型",day.sessions+" sessions  ·  "+day.models+" models")+"\n"+
          duration(day.minutes)+"  ·  "+bytes(day.bytes));
      });
      const start = date(d.dates[d.streakEnd+1-d.streak]), end = date(d.dates[d.streakEnd]);
      text(tr("最长连续 "+d.streak+" 天","Longest streak   "+d.streak+" days")+"  ·  "+start+" – "+end,44,747,16,630,accent,"left",335);
      box(395,735,13,13,heat("neutral",0),2);
      text(tr("无记录","No record"),414,747,14,560,soft,"left",79);
      if(d.dates.some(a=>a.sessions&&!a.tokens)){
        box(503,735,13,13,heat("neutral",0),2); dot(509.5,741.5,3,accent);
        text(tr("有活动，无用量","Active, no tokens"),522,747,14,560,soft,"left",117);
      }
      text(tr("少","Low"),692,747,14,600,soft,"right");
      for(let i=0;i<6;i++) box(703+17*i,735,14,14,heat(highest[0]?.tone,i+1),2);
      text(tr("多","High"),856,747,14,600,soft,"right");
      rule(775);
    }

    // History / Cumulative. The Rust UsageChart supplies the exact weekly stacks,
    // milestone dates and time to each step, including partial calendar weeks.
    function cumulative() {
      const {weeks,series,totals,milestones}=d.cumulative;
      const left=513, width=343, baseline=986, height=128, step=width/totals.length;
      const gap=Math.min(3,step*.22), wide=step-gap;
      const unit=Math.min((height-8)/Math.max(1,...totals),(height-18)/(milestones.at(-1)?.value||1));
      const when=ms=>date({date:new Date(ms)});
      text(tr("累计 Token","Cumulative tokens"),470,819,24,720,ink,"left",218);
      text(tr("截至 ","Through ")+when(weeks.at(-1)-1)+"  ·  "+compact(totals.at(-1),4),856,818,15,560,soft,"right",157);
      box(left,baseline,width,1.5,grid);
      text("0",left-8,baseline,14,520,soft,"right");
      let lastMonth=-1;
      totals.forEach((n,i)=>{
        const x=left+i*step, through=new Date(weeks[i+1]-1);
        if(through.getMonth()!==lastMonth){
          lastMonth=through.getMonth();
          if(lastMonth%2===0) text(month(lastMonth),Math.min(x,826),850,14,520,soft,"left",37);
        }
        if(n>0) {
          const h=Math.max(1,n*unit),r=Math.min(3,wide/3,h);
          c.save(); c.beginPath(); c.roundRect(x+gap/2,baseline-h,wide,h,[r,r,0,0]); c.clip();
          let base=baseline;
          for(const row of series) {
            const amount=row.parts[i]*h/n;
            if(amount<=0) continue;
            c.fillStyle=tint(row.tone);
            c.fillRect(x,base-amount,step,amount);
            if(base<baseline && amount>=3) box(x,base-1,step,1,paper);
            base-=amount;
          }
          c.restore();
        }
        hit(x,849,step,140,tr("截至 ","Through ")+when(weeks[i+1]-1)+"   "+number(n)+" tokens\n"+
          tr("本周新增 ","Added this week   ")+"+"+number(n-(totals[i-1]||0))+"\n"+
          series.map(a=>agentName(a.name)+"   "+number(a.parts[i])).join("\n"));
      });
      milestones.forEach(({value,time,bar,days},i)=>{
        const x=left+bar*step, y=baseline-value*unit;
        text(compact(value),left-8,y+5,14,570,soft,"right",50);
        box(left,y,x-left,1.3,orbit?"#505575":"#b5babb");
        const pace=(!i?"":"+")+days+tr(" 天",days===1?" day":" days");
        if(x-left>71) text(when(time)+(x-left>164?"    "+pace:""),x-10,y-5,14,580,ink,"right",x-left-13);
        dot(x,y,5,paper); dot(x,y,3.5,ink);
      });
      series.forEach((row,i)=>{
        const x=470+i*130;
        box(x,1007,11,11,tint(row.tone),3);
        text(agentName(row.name),x+16,1019,14,620,ink,"left",67);
        text(compact(row.total,3),x+124,1019,14,660,ink,"right",39);
        hit(x,1000,128,25,agentName(row.name)+"  ·  "+number(row.total)+"  ·  "+percent(row.total/d.tokens,1));
      });
    }

    function partners() {
      heading(tr("与我协作的模型","My AI collaborators"),1067,tr(`${modelCount} 个模型  ·  ${apps.length} 个客户端  ·  ${projects.length} 个项目`,`${modelCount} models  ·  ${apps.length} agents  ·  ${projects.length} projects`));
      text(tr("按 Token 数排名","Ranked by tokens"),44,1104,16,640,soft);
      text("Tokens",376,1104,15,650,accent,"right");
      text(tr("占比","Share"),458,1104,15,650,soft,"right");
      text(tr("会话","Sessions"),538,1104,15,650,soft,"right");
      models.slice(0,9).forEach((m,i) => {
        const y = 1136+i*27, share = m.tokens/d.tokens;
        text(String(i+1).padStart(2,"0"),44,y,14,600,soft);
        text(m.name || tr("未标明","Unspecified"),75,y,16.5,i===0?750:550,ink,"left",158);
        box(239,y-10,63,7,grid,3);
        const tone = tones.get(d.chart.names.indexOf(m.name));
        box(239,y-10,63*m.tokens/(models[0].tokens || 1),7,tone?heat(tone,4):color(m.app),3);
        text(compact(m.tokens),376,y,16,700,ink,"right");
        text(percent(share,1),458,y,16,590,ink,"right");
        text(number(m.sessions),538,y,16,500,soft,"right");
        hit(44,y-20,495,26,m.name+"  ·  "+agentName(m.app)+"\n"+number(m.tokens)+" tokens  ·  "+number(m.responses)+tr(" 次回复"," responses"));
      });
      box(556,1090,1.5,268,ink+"30");
      let start = -Math.PI/2;
      apps.forEach((app,i) => {
        const share = d.tokens ? app.tokens/d.tokens : 0, end = start+Math.PI*2*share, y = 1118+i*27;
        if (share>0) {
          const radius = orbit ? 44-i*12 : 38;
          if (orbit) {
            c.beginPath(); c.arc(625,1140,radius,0,Math.PI*2);
            c.strokeStyle = grid; c.lineWidth = 8; c.stroke();
          }
          c.beginPath(); c.arc(625,1140,radius,start,end);
          c.strokeStyle = color(app.name); c.lineWidth = orbit?8:15; c.stroke();
          if (!orbit) start = end;
        }
        dot(689,y-5,5,color(app.name));
        text(agentName(app.name),702,y,15,620,ink,"left",97);
        text(d.tokens ? percent(share,1) : "—",856,y,15,620,ink,"right");
        hit(680,y-20,179,26,agentName(app.name)+"\n"+compact(app.tokens)+" tokens  ·  "+number(app.sessions)+tr(" 次会话"," sessions"));
      });
      text(tr("项目 Token 分布","Project tokens"),579,1218,16,670);
      projects.slice(0,5).forEach((a,i) => {
        const y = 1246+i*26;
        text(names?a.name:tr("项目 ","Project ")+String.fromCharCode(65+i),579,y,15.5,550,ink,"left",102);
        box(690,y-10,94,8,grid,4);
        box(690,y-10,94*a.tokens/(projects[0].tokens || 1),8,accent,4);
        text(compact(a.tokens),856,y,16,630,ink,"right");
      });
      rule(1380);
    }

    function peakDay() {
      const info=d.peak;
      if(!info){
        heading(tr("单日峰值","Peak day"),1430,"");
        text(tr("暂无可比较的每日 Token 用量。","No daily token counts to compare."),44,1510,21,560,soft);
        return;
      }
      const {index,hours,messages,project,projectTokens,tools,calls,responses}=info;
      const day=d.dates[index], i=peak(hours);
      const leaders=d.chart.leaders[index].map(i=>d.chart.names[i]).filter(Boolean);
      const id=projects.findIndex(p=>p.name===project);
      const projectLabel=id<0?"—":names?project:tr("项目 ","Project ")+(id<26?String.fromCharCode(65+id):id+1);
      heading(tr("用量最高的一天","My busiest day"),1430,date(day)+"   ·   "+weekday((day.date.getDay()+6)%7)+"   ·   "+compact(day.tokens,4)+" tokens");
      text(tr(day.sessions+" 次会话   ·   "+messages+" 条消息   ·   "+duration(day.minutes),
        day.sessions+" sessions   ·   "+messages+" messages   ·   "+duration(day.minutes)),44,1467,17,610,ink,"left",399);
      const max=hours[i]||1;
      hours.forEach((n,h)=>{
        const x=44+h*16.25, size=n?Math.max(2,n/max*86):0;
        box(x,1579,13,1.5,soft);
        if(size)box(x,1579-size,13,size,h===i?rust:accent,2);
        hit(x,1480,16.25,122,hour(h)+"–"+hour(h+1)+"\n"+number(n)+" tokens");
        if(h%4===0)text(hour(h),x,1601,14,540,soft);
      });
      text(tr("最忙时段  ","Peak   ")+hour(i)+"–"+hour(i+1)+"  ·  "+compact(hours[i],4)+" tokens",44,1634,16,650,rust,"left",398);
      text(tr("主要项目","Top project"),474,1467,16,570,soft);
      text(projectLabel,856,1467,17,670,ink,"right",252);
      if(id>=0)hit(474,1444,382,29,projectLabel+"   ·   "+number(projectTokens)+" tokens");
      text(tr("主力模型","Top model"),474,1497,16,570,soft);
      text(leaders.join(" + ")||"—",856,1497,17,670,ink,"right",255);
      text(tr(number(responses)+" 次回复   ·   "+number(tools)+" 次工具调用",
        number(responses)+" responses   ·   "+number(tools)+" tool calls"),474,1534,16,650,ink,"left",382);
      const labels=zh?["对话","图像处理","文件操作","搜索","Git 操作","运行命令","其他工具","其他"]:
        ["Conversation","Images","File operations","Search","Git","Commands","Other tools","Other"];
      const actions=calls.map((n,i)=>({n,i})).filter(a=>a.n).sort((a,b)=>b.n-a.n);
      actions.slice(0,4).forEach(({n,i},k)=>{
        const y=1562+k*25;
        text(labels[i],474,y,15,570,soft,"left",122);
        box(604,y-10,175,8,grid,4);
        box(604,y-10,Math.max(2,175*n/actions[0].n),8,accent,4);
        text(number(n),856,y,16,680,ink,"right",69);
        hit(474,y-17,382,24,labels[i]+" · "+number(n)+"  "+percent(n/tools,1));
      });
    }

    // The two halves share the same title, axis and caption baselines in all three editions.
    function rhythmAndCumulative() {
      const slot=peak(d.messages),day=Math.floor(slot/24),h=slot%24;
      heading(tr("每周开发节奏","Weekly rhythm"),819,"");
      text(number(sum(d.messages))+tr(" 条本人消息"," messages sent"),433,818,15,560,soft,"right",151);
      box(450,799,1.5,225,grid);
      for(let i=0;i<24;i+=4) text(hour(i),84+i*14.6,850,14,520,soft);
      for(let row=0;row<7;row++){
        text(weekday(row),44,877+row*17.7,14,550,soft);
        for(let col=0;col<24;col++){
          const i=row*24+col,x=84+col*14.6,y=864+row*17.7;
          box(x,y,12.8,15.6,heat("work",d.workLevels[i]),2.3);
          hit(x,y,14.6,17.7,weekday(row)+" "+hour(col)+"–"+hour(col+1)+"\n"+number(d.messages[i])+tr(" 条本人消息"," messages sent"));
        }
      }
      if(d.messages[slot]) text(tr("高峰  ","Peak   ")+weekday(day)+" "+hour(h)+"–"+hour(h+1)+"  ·  "+number(d.messages[slot])+tr(" 条"," messages"),44,1019,16,620,accent,"left",387);
      cumulative();
      rule(1041);
    }

    function ending() {
      const first=d.dates.find(day=>day.sessions);
      let running=0;
      const halfway=d.dates.find(day=>(running+=day.tokens||0)>=d.tokens/2);
      const start=d.dates[d.streakEnd+1-d.streak], end=d.dates[d.streakEnd];
      const background=press?"#f7c444":orbit?"#0b1025":p.base;
      const label=press?"#181819":white, tint=press?"#181819":glow;
      box(0,1684,900,266,background);
      AnnualEditions.ending(c,d,edition,p);
      box(0,1684,225,266,background);
      text(tr("年度里程碑","Year in milestones"),44,1733,27,710,label,"left",415);
      const marks=[
        [date(first),tr("今年首次记录","First recorded activity")],
        [date(start)+" – "+date(end),tr("连续开发 "+d.streak+" 天",d.streak+" days in a row")],
        [date(halfway),tr("累计达到全年一半用量","Half of the year’s tokens")]
      ];
      if (!d.tokens) marks.pop();
      box(49,1770,1.5,(marks.length-1)*42,tint+"80");
      marks.forEach(([when,what],i)=>{
        const y=1776+42*i;
        dot(50,y-6,5,press?"#b83216":gold);
        text(when,68,y,16,590,tint,"left",157);
        text(what,237,y,18,680,label,"left",282);
      });
      text("agentsDash   /   "+d.year+"     "+date(d.dates[0])+" – "+date(d.dates[d.last]),44,1919,16,610,tint,"left",418);
    }

    c.save(); c.scale(canvas.width/900,canvas.height/1950);
    box(0,0,900,1950,paper);
    cover();
    // Identical geometry and hit regions for every edition.
    for (const [render,dy,top,height] of [
      [yearGrid,30,510,295], [rhythmAndCumulative,24,805,260],
      [partners,42,1065,357], [peakDay,36,1422,262]
    ]) {
      offset=dy;
      section++;
      if(orbit) box(21,top+3,858,height-7,"#141b36",20);
      if(press && section%2===0) box(0,top,900,height,"#ece6dd");
      c.save(); c.translate(0,dy); render(); c.restore();
    }
    offset=0;
    ending();
    c.restore();
    canvas.setAttribute("aria-label",transcript.join(" · "));
    return areas;
  }
  return {paint,compact};
})();
