# Helpers and first forms of the scenes; build.py uses and replaces them.
import re,sys,subprocess,os,glob
S=os.path.dirname(os.path.abspath(__file__)); FL=glob.glob(S+'/fluent/package/portraits')[0]
def ic(n,w='regular',st=''):
    for z in (16,20,24):
        f=f'{FL}/{n}_{z}_{w}.svg'
        if os.path.exists(f): break
    s=open(f).read(); vb=re.search(r'viewBox="([^"]+)"',s)[1]
    return f'<svg class="i" style="{st}" viewBox="{vb}">'+re.sub(r'fill="#[0-9A-Fa-f]+"','',re.search(r'<svg[^>]*>(.*)</svg>',s,re.S)[1])+'</svg>'
# Marks: one to four flat shapes on a field of 20, in two tones of one hue.
HUE=dict(jade=('#10B981','#7BE8C3','#047857'),orange=('#F97316','#FFC08A','#C2410C'),blue=('#2F6BFF','#A3C4FF','#1D3FBF'),pink=('#EC4899','#FBB0D6','#BE185D'),violet=('#7C5CFF','#CBBEFF','#4C2FD1'),teal=('#06A6C4','#8BE3F2','#0E6F86'),lime=('#65B01E','#C4EA86','#3F7A0F'),slate=('#64748B','#BDC8D7','#334155'))
R=10
def q(x,y,c,t):
    X,Y=x*R,y*R; cx,cy={'tl':(X,Y),'tr':(X+R,Y),'br':(X+R,Y+R),'bl':(X,Y+R)}[c]
    a={'tl':((X+R,Y),(X,Y+R)),'tr':((X+R,Y+R),(X,Y)),'br':((X,Y+R),(X+R,Y)),'bl':((X,Y),(X+R,Y+R))}[c]
    return f'<path d="M{cx} {cy}L{a[0][0]} {a[0][1]}A{R} {R} 0 0 1 {a[1][0]} {a[1][1]}Z" fill="{t}"/>'
def leaf(x,y,d,t):
    X,Y=x*R,y*R
    return f'<path d="M{X} {Y}A{R} {R} 0 0 1 {X+R} {Y+R}A{R} {R} 0 0 1 {X} {Y}Z" fill="{t}"/>' if d=='a' else f'<path d="M{X+R} {Y}A{R} {R} 0 0 1 {X} {Y+R}A{R} {R} 0 0 1 {X+R} {Y}Z" fill="{t}"/>'
def petal(x,y,c,t):
    X,Y=x*R,y*R; v=[0 if c==z else 5 for z in('tl','tr','br','bl')]
    return f'<path d="M{X+v[0]} {Y}H{X+R-v[1]}A{v[1]} {v[1]} 0 0 1 {X+R} {Y+v[1]}V{Y+R-v[2]}A{v[2]} {v[2]} 0 0 1 {X+R-v[2]} {Y+R}H{X+v[3]}A{v[3]} {v[3]} 0 0 1 {X} {Y+R-v[3]}V{Y+v[0]}A{v[0]} {v[0]} 0 0 1 {X+v[0]} {Y}Z" fill="{t}"/>'
def sign(s,a,b,d): return dict(
 clover=lambda:petal(0,0,'br',a)+petal(1,0,'bl',b)+petal(0,1,'tr',b)+petal(1,1,'tl',a),
 rings=lambda:f'<circle cx="7" cy="10" r="7" fill="{a}"/><circle cx="13" cy="10" r="7" fill="{b}"/><path d="M10 3.675A7 7 0 0 1 10 16.325A7 7 0 0 1 10 3.675Z" fill="{d}"/>',
 swan=lambda:q(0,0,'br',a)+q(1,0,'tl',b)+q(0,1,'br',b)+q(1,1,'tl',a),
 mill=lambda:q(0,0,'tr',a)+q(1,0,'br',b)+q(0,1,'tl',b)+q(1,1,'bl',a),
 arc=lambda:f'<path d="M0 20A20 20 0 0 1 20 0V7A13 13 0 0 0 7 20Z" fill="{a}"/><path d="M10 20A10 10 0 0 1 20 10V20Z" fill="{b}"/>',
 hills=lambda:f'<path d="M0 10A10 10 0 0 1 20 10Z" fill="{b}"/><path d="M0 20A10 10 0 0 1 20 20Z" fill="{a}"/>',
 leaves=lambda:leaf(0,0,'a',b)+leaf(1,0,'b',a)+leaf(0,1,'b',a)+leaf(1,1,'a',b),
 steps=lambda:f'<path d="M0 0H10V10H0Z" fill="{b}"/>'+q(1,0,'bl',a)+q(0,1,'tr',a)+f'<circle cx="15" cy="15" r="5" fill="{b}"/>')[s]()
BOT=dict(a=('clover','jade','阿青'),b=('rings','orange','老白'),c=('arc','violet','小雨'),d=('mill','pink','文档员'),f=('swan','blue','北斗'),g=('hills','teal','巡逻'),h=('leaves','lime','园丁'),i=('steps','slate','账房'))
def mk(k,z=22):
    if k=='mia': body='<path d="M0 20V8.500A5.750 5.750 0 0 1 11.500 8.500V20Z" fill="#FF5630"/><path d="M8.500 20V8.500A5.750 5.750 0 0 1 20 8.500V20Z" fill="#FFB199"/><path d="M8.500 20V8.500A5.750 5.750 0 0 1 10 4.632A5.750 5.750 0 0 1 11.500 8.500V20Z" fill="#D63A1E"/>'
    else: s,h,_=BOT[k]; body=sign(s,*HUE[h])
    return f'<svg class="mk" width="{z}" height="{z}" viewBox="0 0 20 20">{body}</svg>'
def nm(k): return f'color-mix(in oklab,{HUE[BOT[k][1]][0]} var(--nm),var(--nb))'
def gl(s,z=14):
    a=dict(work='<circle cx="8" cy="8" r="6" fill="none" stroke="var(--track)" stroke-width="2"/><path d="M8 2A6 6 0 0 1 13.200 11" fill="none" stroke="var(--amb)" stroke-width="2" stroke-linecap="round"/>',
    need='<circle cx="8" cy="8" r="7" fill="var(--sig)"/><path d="M8 4.500v4" stroke="var(--bang,#fff)" stroke-width="1.800" stroke-linecap="round"/><circle cx="8" cy="11.300" r="1.050" fill="var(--bang,#fff)"/>',
    done='<circle cx="8" cy="8" r="7" fill="var(--grn)"/><path d="m5 8.200 2.100 2.100 4-4.300" fill="none" stroke="#fff" stroke-width="1.700" stroke-linecap="round" stroke-linejoin="round"/>',
    plan='<circle cx="8" cy="8" r="6.200" fill="none" stroke="var(--faint)" stroke-width="1.500" stroke-dasharray="2.400 2.470"/>',
    wait='<circle cx="8" cy="8" r="6.200" fill="none" stroke="var(--blue)" stroke-width="1.600"/><path d="M8 4.900V8l2 1.400" fill="none" stroke="var(--blue)" stroke-width="1.600" stroke-linecap="round" stroke-linejoin="round"/>')[s]
    return f'<svg class="gl" style="width:{z}px;height:{z}px" viewBox="0 0 16 16">{a}</svg>'
KC=dict(blue='--blue',amber='--amb',green='--grn',violet='--vio',coral='--sig',cyan='--cy')
wk=lambda i,c:f'<span style="color:var({KC[c]})">{ic(i,"filled")}</span>'
def me(z): return f'<span style="width:{z}px;height:{z}px;border-radius:50%;background:var(--sel);display:grid;place-items:center;font-weight:500;font-size:{round(z*.46,1)}px;flex:none">林</span>'
kb=lambda t:f'<span class="kb">{t}</span>'
def bot(k,st,line,x,on=False): return f'<div class="bot {"on" if on else ""}">{mk(k,22)}<div class="sp"><div class="t m" style="line-height:17px">{BOT[k][2]}</div><div class="t x {"soft" if st=="need" else "faint"}" style="line-height:16px">{line}</div></div><div class="r g6"><span class="xx faint">{x}</span>{gl(st) if st else ""}</div></div>'
def kid(a,t,x,on=False): return f'<div class="kid {"on" if on else ""}">{a}<span class="t sp">{t}</span><span class="xx faint" style="font-weight:400">{x}</span></div>'
def foot(busy=True): return ('' if not busy else f'<div style="padding:0 8px 9px"><div class="r x faint" style="margin-bottom:6px"><span class="sp">今天 1.2M token</span>{ic("pause")}</div><div style="display:flex;gap:2px;height:3px"><i style="flex:62;border-radius:2px;background:#F97316"></i><i style="flex:27;border-radius:2px;background:#64748B"></i><i style="flex:11;border-radius:2px;background:#7C5CFF"></i></div></div>')+f'<div class="r g8" style="height:34px;padding:0 2px 0 6px;box-shadow:0 -1px 0 var(--line2)">{me(20)}<span class="sp">林</span><span class="ib">{ic("alert")}</span><span class="ib">{ic("settings")}</span></div>'
def side(on='',sel='a',k=1,start=False):
    n=lambda key,i,t,x='':f'<div class="nav {"on" if on==key else ""}">{ic(i,"filled" if on==key else "regular")}<span class="sp">{t}</span>{x}</div>'
    kids=f'<div class="kids">{kid(ic("home","filled" if k==1 else "regular"),"主会话","2 分",k==1)}{kid(gl("work"),"补四字节表情的测试","4 分",k==2)}{kid(gl("work"),"给读取端的错误命名","9 分")}{kid(gl("done"),"复现丢字的问题","21 分")}</div>'
    bots=f'<div class="bot">{ic("add_circle","regular","width:22px;height:22px;color:var(--faint)")}<div><div class="m" style="line-height:17px">请一个 bot</div><div class="x faint" style="line-height:16px">起个名字就能用</div></div></div>' if start else bot('a','need','合并到 main 吗？','2 分',sel=='a')+(kids if sel=='a' else '')+bot('b','work','正在看 PR 214','6 分')+bot('f','work','正在比较两个版本的日志','1 分')+bot('d','need','可以运行这条命令吗？','刚刚')+bot('c','wait','CI 通过以后发布 0.9','1 时')
    plus=f'<span class="ib" style="width:22px;height:22px">{ic("add")}</span>'
    return f'''<div class="side"><div class="r brand">{mk("mia",18)}<span class="b sp" style="font-size:14px;letter-spacing:-.01em">mia</span><span class="ib">{ic("panel_left")}</span></div>
<div class="r g8" style="height:28px;border-radius:6px;background:var(--raise);box-shadow:var(--e1);padding:0 8px;color:var(--faint);margin:2px 0 8px">{ic("search")}<span class="sp">搜索或吩咐</span><span class="xx">Ctrl K</span></div>
{n("in","mail_inbox","等你","" if start else "<span class=badge>2</span>")}{n("all","grid","总览","" if start else "<span class='xx faint'>8</span>")}{n("msg","chat_multiple","消息")}{n("auto","clock","自动化")}
<div class="cat"><span class="sp">Bot</span>{plus}</div>{bots}
<div class="cat"><span class="sp">项目</span>{plus}</div><div class="nav">{ic("folder")}<span class="sp">shop-web</span></div>{"" if start else f'<div class="kids" style="margin-left:16px">{kid(gl("work"),"结算页改成两栏","12 分")}</div>'}
<div style="margin-top:auto"></div>{foot(not start)}</div>'''
WIN=f'<span class="ib">{ic("subtract")}</span><span class="ib">{ic("maximize")}</span><span class="ib">{ic("dismiss")}</span>'
def top(ts,on=0,x='',win=False): return '<div class="top">'+''.join(f'<span class="tab {"on" if i==on else ""}">{a}<span class="t">{t}</span>{ic("dismiss","regular","width:11px;height:11px;color:var(--faint)") if i==on and a else ""}</span>' for i,(a,t) in enumerate(ts))+(f'<span class="ib">{ic("add")}</span>' if ts and ts[0][0] else '')+f'<span class="sp"></span>{x}{"<span style=width:8px></span>"+WIN if win else ""}</div>'
seg=lambda a,b,n=0:f'<span class="seg"><b class="{"on" if n==0 else ""}">{a}</b><b class="{"on" if n==1 else ""}">{b}</b></span>'
SPL=f'<span class="ib">{ic("split_vertical")}</span>'; PAN=lambda on:f'<span class="ib {"on" if on else ""}">{ic("panel_right","filled" if on else "regular")}</span>'
pill=lambda a,t:f'<span class="pill">{a}{t}</span>'; did=lambda i,c,t:f'<div class="did">{wk(i,c)}{t}</div>'
fold=lambda t:f'<div class="fold">{ic("chevron_right","regular","width:12px;height:12px")}{t}</div>'
code=lambda t:f'<span class="mono" style="color:var(--ink)">{t}</span>'
plus_=lambda a,b='':f'<span class="m" style="color:var(--green)">+{a}</span>'+(f'<span class="m" style="color:var(--red)">−{b}</span>' if b else '')
def box(p,model,busy=False,ask='',u=()): return f'<div class="box">{ask}<div class="in">{p}</div><div class="br"><span class="ib">{ic("add")}</span><span class="pick">{ic("shield_checkmark")}先问再做</span><span class="sp"></span><span class="pick">{model}{ic("chevron_down","regular","width:12px;height:12px")}</span><span class="go">{ic("stop" if busy else "arrow_up","filled")}</span></div></div>'+('<div class="under">'+''.join(f'<span class="r g4">{ic(i)}{t}</span>' for i,t in u)+'</div>' if u else '<div style="height:12px"></div>')
def answers(*a): return ''.join(f'<span class="bt {"p" if i==0 else ""}">{t}{kb(i+1)}</span>' for i,t in enumerate(a))
ASK=f'<div style="padding:12px 13px 12px;box-shadow:0 1px 0 var(--line)"><div class="r g8">{gl("need",15)}<span class="m" style="font-size:13px">现在合并到 main 吗？</span><span class="sp"></span><span class="r g6 x faint">{ic("branch")}fix/decoder {plus_(86,12)} 3 个文件</span></div><div class="r g6" style="margin-top:10px">{answers("合并","先看改动","再等等")}</div></div>'
DIFF=f'''<div class="dc"><div class="h">{ic("document","regular","color:var(--faint)")}<span class="mono sp">src/stream/decoder.rs</span>{plus_(3,1)}</div><div style="padding:5px 0">
<div class="dl"><u>41</u><s> </s><span><span class="k">pub fn</span> <span class="f">feed</span>(&amp;<span class="k">mut</span> self, bytes: &amp;[<span class="y">u8</span>]) -&gt; <span class="y">String</span> {{</span></div>
<div class="dl d"><u>42</u><s>−</s><span>    <span class="y">String</span>::<span class="f">from_utf8_lossy</span>(bytes).<span class="f">into_owned</span>()</span></div>
<div class="dl a"><u>42</u><s>+</s><span>    self.tail.<span class="f">extend_from_slice</span>(bytes);</span></div>
<div class="dl a"><u>43</u><s>+</s><span>    <span class="k">let</span> whole = <span class="f">complete_prefix</span>(&amp;self.tail);</span></div>
<div class="dl a"><u>44</u><s>+</s><span>    <span class="y">String</span>::<span class="f">from_utf8_lossy</span>(&amp;self.tail.<span class="f">drain</span>(..whole))</span></div></div></div>'''
def talk(): return f'''<div class="talk"><div class="col">
<div class="me">昨晚有什么要紧的吗？明天要发版</div><div style="height:14px"></div>
<div class="tx">没有拦着发版的。小雨在等 CI，通过就能打标签。</div><div style="height:18px"></div>
<div class="mark">{ic("clock","regular","width:12px;height:12px")}9:00 · 早上的问题汇总</div><div style="height:12px"></div>
<div class="tx">夜里来了 3 个新问题，都不急。最值得先看的是流式输出偶尔丢字，已经有 4 个人提到。</div><div style="height:14px"></div>
<div class="me">先修丢字这个，别的排到后面</div><div style="height:14px"></div>
{fold("用了 48 秒 · 读了 3 个文件，跑了 1 个命令")}
<div class="tx" style="margin-top:4px">复现了：四字节的 emoji 正好被切在两块数据之间时，<span class="code">Decoder::feed</span> 会丢掉前半个字符。</div><div style="height:8px"></div>
{did("task_list_square_ltr","amber",f"开始了{pill(gl('work',13),'修复流式解码器')}")}{did("people","cyan",f"交给{pill(gl('work',13),'补四字节表情的测试')}{pill(gl('work',13),'给读取端的错误命名')}")}
<div style="height:12px"></div>{fold("用了 6 分 12 秒 · 改了 3 个文件，跑了 7 个命令")}
<div class="tx" style="margin:4px 0 11px">修好了。没收完的字节现在留到下一块再解码，新的测试在每个位置都切了一次。</div>{DIFF}<div style="height:18px"></div></div></div>
<div class="col">{box("或者直接说你的想法","Claude Code · Opus · high",False,ASK,(("folder","shop-web"),("branch","fix/decoder")))}</div>'''
bar=lambda d,n,w='':f'<span style="display:flex;gap:3px;{w}">'+''.join(f'<i style="flex:1;height:3px;border-radius:2px;background:var({"--grn" if i<d else "--amb" if i==d else "--track"})"></i>' for i in range(n))+'</span>'
def panel():
    it=lambda s,t,x,more='':f'<div class="it"><div class="r">{gl(s)}<span class="t sp">{t}</span><span class="xx faint">{x}</span></div>{more}</div>'
    pl=lambda t,d,n:f'<div class="r g8 xx faint" style="margin:3px 0 1px 23px;height:auto"><span class="t">{t}</span>{bar(d,n,"flex:1;min-width:60px")}<span>{d+1}/{n}</span></div>'
    gh=lambda t,n:f'<div class="gh"><span>{t}</span><span style="opacity:.8">{n}</span></div>'
    return f'''<div class="pane">{top([('','事项'),('','改动'),('','文件'),('','浏览器')],0,'',True)}
<div class="r g12" style="padding:18px 16px 6px">{mk("a",34)}<div class="sp"><div class="b" style="font-size:15px;line-height:21px">阿青</div><div class="x faint">写代码，记得 shop-web 的约定</div></div><span class="ib">{ic("settings")}</span></div>
<div style="padding:0 8px">{gh("等你",1)}{it("need","修复流式解码器","2 分")}{gh("进行中",2)}{it("work","整理错误类型","41 分",pl("改写入端",2,5))}{it("work","给日志加上会话编号","6 分",pl("找出所有写日志的地方",0,3))}{gh("等别人",1)}{it("wait","升级到新版协议","等 CI")}{gh("打算做",2)}{it("plan","长回复滚动时会卡","1 天")}{it("plan","把日期换成当地时间","2 天")}{gh("做完了",14)}{it("done","登录后回到原来的页面","3 时")}{it("done","复现丢字的问题","昨天")}{gh("自动化",1)}<div class="it"><div class="r"><span style="color:var(--faint)">{ic("clock","regular","width:14px;height:14px")}</span><span class="t sp">早上的问题汇总</span><span class="xx faint">每天 9:00</span></div></div></div></div>'''
def frame(s,b): return f'<div class="app">{s}{b}</div>'
def work():
    return frame(side(),f'<div class="stage" style="grid-template-columns:minmax(0,1fr) 300px"><div class="pane">{top([(mk("a",14),"阿青"),(mk("b",14),"检查 PR 214"),(mk("f",14),"查超时")],0,seg("聊天","终端")+SPL+PAN(True))}{talk()}</div>{panel()}</div>')
def term():
    c=lambda x,s:f'<span style="color:var({s})">{x}</span>'
    return f'''<div class="term"><div>{c('•','--faint')} <span class="soft">先看审查意见，再对着改动逐个核对。</span>

{c('•','--green')} <b style="font-weight:600">Ran</b> git diff main...pr-214 --stat
  {c('└ src/stream/reader.rs | 88 ','--faint')}{c('++++++++','--green')}{c('---','--red')}
    {c('src/stream/writer.rs | 41 ','--faint')}{c('+++++','--green')}{c('-','--red')}

{c('•','--violet')} <b style="font-weight:600">Explored</b>
  {c('└ Read reader.rs, writer.rs','--faint')}

{c('•','--faint')} 第 88 行：错误被吞掉了，调用方不会知道读取失败。

{c('◦ 正在看 src/stream/writer.rs (6m 04s · esc 中断)','--faint')}

<span style="display:block;box-shadow:0 -1px 0 var(--line);margin:4px -15px 0;padding:9px 15px 0">› <span style="display:inline-block;width:6px;height:13px;background:var(--ink);vertical-align:-2px"></span> <span class="faint">Ask Codex to do anything</span></span></div></div>'''
def split():
    left=f'''<div class="pane act" style="grid-row:1/3">{top([(mk("a",14),"补四字节表情的测试"),(mk("a",14),"阿青")],0,seg("聊天","终端")+SPL+PAN(False))}<div class="talk"><div class="col" style="padding:0 20px">
<div class="r g10" style="align-items:flex-start">{mk("a",20)}<div class="sp"><div class="r g8"><span class="m" style="color:{nm("a")}">阿青</span><span class="faint xx">交代任务 · 16:41</span></div><div class="tx">从现在的分支开始，解码器会留住没收完的字符。用四字节的 emoji 写个测试，在每个位置都切一次。</div></div></div>
<div style="height:14px"></div>{did("document_text","blue",f"读了 {code('decoder.rs')} 和 {code('tests/stream.rs')}")}{did("search","violet",f"搜索 {code('emoji')} <span class=faint>没有结果</span>")}{did("edit","amber",f"新建了 {code('tests/emoji.rs')} {plus_(42)}")}
<div class="tx" style="margin-top:9px">还没有四字节字符的测试。我会在每个可能的位置把它切开，<span class="code">Decoder::feed</span> 每次都该给出同样的文字。</div>
<div style="margin:14px 0 13px"><div class="r x" style="margin-bottom:7px"><span class="sp">在每个位置切开</span><span class="faint">3 / 5</span></div>{bar(2,5)}</div>
<div class="dc"><div class="h">{wk("window_console","green")}<span class="mono sp">cargo test --test emoji</span><span class="xx faint">12 秒</span>{gl("work")}</div><div class="mono soft" style="padding:7px 12px 9px 35px;line-height:18px">test splits_every_byte ... <span style="color:var(--green)">ok</span><br>test keeps_the_tail ... <span style="color:var(--green)">ok</span></div></div>
<div style="height:16px"></div><div class="me">顺便看看组合表情会不会也断开</div><div class="xx faint" style="text-align:right;margin:3px 2px 14px">这一步做完就看</div></div></div>
<div style="padding:0 12px"><div class="r g8 x soft" style="padding:0 4px 9px">{gl("work")}正在运行测试<span class="faint">4 分 12 秒</span></div>{box("跟这个 worker 说点什么","Claude Code · Opus · high",True,"",(("folder","shop-web"),("branch","mia/emoji-test")))}</div></div>'''
    b=f'<div class="pane">{top([(mk("b",14),"检查 PR 214")],0,seg("聊天","终端",1)+SPL,True)}{term()}</div>'
    web=f'''<div class="pane">{top([(ic("globe"),"结算页"),(mk("f",14),"查超时")],0,SPL)}<div class="r g4" style="height:36px;padding:0 6px;box-shadow:0 1px 0 var(--line);flex:none"><span class="ib">{ic("arrow_left")}</span><span class="ib" style="opacity:.45">{ic("arrow_right")}</span><span class="ib">{ic("arrow_clockwise")}</span><div class="sp t x" style="height:24px;line-height:24px;border-radius:6px;background:var(--psel);padding:0 10px">localhost:3000/checkout</div><span class="r g6 x soft" style="padding:0 6px 0 8px">{mk("f",13)}北斗在操作</span><span class="bt" style="height:24px">我来</span></div>
<div style="flex:1;background:#fff;color:#1b1f2b;position:relative;padding:18px 22px"><div style="font-size:15px;font-weight:600">确认订单</div><div style="display:grid;grid-template-columns:1fr 1fr;gap:12px;margin-top:12px"><div><div class="xx" style="color:#667">城市</div><div style="height:30px;border-radius:7px;border:1px solid #dfe2ea;padding:5px 10px;margin-top:3px">杭州</div></div><div><div class="xx" style="color:#667">邮编</div><div style="height:30px;border-radius:7px;border:1px solid #dfe2ea;padding:5px 10px;margin-top:3px">310000</div></div></div><div style="margin-top:14px;display:inline-block;background:#17191E;color:#fff;font-weight:500;border-radius:7px;padding:6px 18px">付款</div><i style="position:absolute;left:44px;top:109px;width:26px;height:26px;border-radius:50%;border:2px solid #2F6BFF"></i></div></div>'''
    return frame(side(k=2),f'<div class="stage" style="grid-template-columns:minmax(0,1.1fr) minmax(0,1fr);grid-template-rows:minmax(0,1.05fr) minmax(0,1fr)">{left}{b}{web}</div>')
def inbox():
    def card(k,item,q_,sub,more,ans): return f'<div class="box" style="padding:15px 16px 14px"><div class="r g8 x faint">{mk(k,16)}<span class="m" style="color:var(--ink)">{BOT[k][2]}</span><span class="sp t">{item}</span>{ic("open")}</div><div class="r g8" style="margin-top:11px">{gl("need",15)}<span class="m" style="font-size:14px;line-height:20px">{q_}</span></div><div class="soft" style="margin:3px 0 0 23px">{sub}</div><div style="margin:10px 0 0 23px">{more}</div><div class="r g6" style="margin:13px 0 0 23px">{ans}<span class="sp"></span><span class="ib">{ic("chat")}</span></div></div>'
    w='background:var(--well);box-shadow:inset 0 0 0 1px var(--line);border-radius:7px;height:32px;padding:0 11px;gap:8px'
    a=card('a','修复流式解码器 · 2 分','现在合并到 main 吗？','测试都过了，改动只在解码器里。',f'<div class="r x" style="{w}">{ic("branch","regular","color:var(--vio)")}<span>fix/decoder</span><span class="faint sp">到 main</span>{plus_(86,12)}<span class="faint">3 个文件</span></div>',answers('合并','先看改动','再等等'))
    b=card('d','更新接口文档 · 刚刚','可以运行这条命令吗？','发布新的页面，发版说明里的链接才能打开。',f'<div class="r" style="{w}">{wk("window_console","green")}<span class="mono">npm publish --access public ./docs/api</span></div>',f'<span class="bt p">这次允许</span><span class="bt">以后都允许</span><span class="bt">不允许</span>')
    row=lambda k,t,s,p,x:f'<div class="sr">{mk(k,20)}<div class="sp"><div class="t" style="line-height:17px">{t}</div><div class="t xx faint" style="line-height:16px">{s}</div></div><span style="width:110px">{p}</span><span class="xx faint" style="width:30px;text-align:right">{x}</span>{gl("work")}</div>'
    body=f'''<div class="pane">{top([],0,'',True)}<div class="page" style="padding-top:30px"><h1>2 件事等你决定</h1><div class="soft" style="margin:1px 0 18px">其他 3 件都在顺利进行。</div>{a}<div style="height:10px"></div>{b}<div class="r g6 x faint" style="margin:24px 2px 8px">进行中 3</div><div class="grp">{row('a','补四字节表情的测试','阿青 · 正在运行 cargo test',bar(2,5),'4 分')}{row('b','检查 PR 214','老白 · 正在看 writer.rs',bar(4,7),'6 分')}{row('f','查超时','北斗 · 正在打开结算页','','1 分')}</div></div></div>'''
    return frame(side('in',''),f'<div class="stage">{body}</div>')
def overview():
    def tile(k,st,t,sub,body,ft): return f'<div class="tile"><div class="r g10">{mk(k,22) if k!="x" else ic("folder","regular","width:22px;height:22px;color:var(--faint)")}<div class="sp"><div class="t m" style="line-height:17px">{t}</div><div class="t xx faint" style="line-height:16px">{sub}</div></div>{gl(st,15)}</div><div style="flex:1;min-height:0;overflow:hidden;margin-top:11px">{body}</div><div style="padding-top:10px">{ft}</div></div>'
    lv=lambda t,x:f'<div class="r x faint"><span class="t sp">{t}</span><span>{x}</span></div>'
    pl=lambda t,d,n:f'<div class="r xx faint" style="margin:11px 0 6px"><span class="t sp">{t}</span><span>{d+1} / {n}</span></div>{bar(d,n)}'
    out=lambda *l:'<div class="mono soft" style="margin-top:9px;background:var(--well);box-shadow:inset 0 0 0 1px var(--line);border-radius:6px;padding:5px 10px;font-size:11px;line-height:17px">'+'<br>'.join(l)+'</div>'
    ok='<span style="color:var(--green)">ok</span>'; an=lambda *a:'<div class="r g6">'+''.join(f'<span class="bt {"p" if i==0 else ""}" style="height:24px">{t}</span>' for i,t in enumerate(a))+'</div>'
    c=[tile('a','need','修复流式解码器','阿青',f'<div class="m">现在合并到 main 吗？</div><div class="soft x" style="margin-top:2px">测试都过了，改动只在解码器里。</div><div class="r g6 x faint" style="margin-top:8px">{ic("branch")}fix/decoder {plus_(86,12)}</div>',an('合并','先看改动','再等等')),
    tile('d','need','更新接口文档','文档员',f'<div class="m">可以运行这条命令吗？</div><div class="soft x" style="margin-top:2px">发布新的页面，链接才能打开。</div>{out("npm publish ./docs/api")}',an('这次允许','以后都允许','不允许')),
    tile('a','work','补四字节表情的测试','阿青的 worker',f'我会在每个可能的位置把它切开。{pl("在每个位置切开",2,5)}{out(f"test keeps_the_tail ... {ok}")}',lv('正在运行 cargo test','4 分')),
    tile('b','work','检查 PR 214','老白 · 终端',f'第 88 行：错误被吞掉了，调用方不会知道读取失败。{pl("看 writer.rs",4,7)}',lv('正在看 src/stream/writer.rs','6 分')),
    tile('f','work','查超时','北斗','超时都集中在 03:10 之后，那时刚好发过一版。我去比一下两个版本的连接池设置。',lv('正在打开 localhost:3000/checkout','1 分')),
    tile('a','work','给读取端的错误命名','阿青的 worker',f'{did("edit","amber",f"改了 {code("reader.rs")} {plus_(31)}")}{did("edit","amber",f"改了 {code("error.rs")} {plus_(18)}")}<div style="margin-top:5px">读取失败和内容不完整现在是两种错误了。</div>',lv('正在运行 cargo clippy','9 分')),
    tile('x','work','结算页改成两栏','shop-web · 你的会话',f'两栏在 960 以下会并成一栏，付款按钮始终看得见。{pl("调整手机上的间距",3,4)}',lv('正在改 checkout.css','12 分')),
    tile('c','wait','发布 0.9','小雨','变更日志写好了，标签也打好了。CI 通过以后我就发布。',lv('等 CI 通过','1 时')),
    f'<div style="border-radius:9px;box-shadow:inset 0 0 0 1px var(--line2);display:grid;place-content:center;justify-items:center;gap:6px;color:var(--faint)">{ic("add")}<span class="x">再开始一件</span></div>']
    return frame(side('all',''),f'<div class="stage"><div class="pane">{top([],0,seg("全部 8","等你 2"),True)}<div style="padding:18px 20px 14px"><h1 style="font-size:19px;line-height:26px;font-weight:600;letter-spacing:-.01em">总览</h1><div class="soft">5 个在忙，2 个等你，1 个等 CI</div></div><div style="flex:1;min-height:0;display:grid;grid-template-columns:repeat(3,minmax(0,1fr));grid-auto-rows:188px;gap:12px;padding:0 20px 20px">{"".join(c)}</div></div></div>')
def settings():
    n=lambda i,t,on=False:f'<div class="nav {"on" if on else ""}">{ic(i,"filled" if on else "regular")}<span class="sp">{t}</span></div>'
    left=f'''<div class="side"><div class="r g4" style="height:36px"><span class="ib">{ic("arrow_left")}</span><span class="b" style="font-size:14px">设置</span></div><div class="cat" style="margin-top:6px">mia</div>{n('person','名字和头像')}{n('color','外观和语言')}{n('alert','通知')}{n('keyboard','快捷键')}<div class="cat">Agent</div>{n('bot','Agent',True)}{n('gauge','用量和上限')}{n('globe','浏览器')}<div class="cat">mia 自己用的 AI</div>{n('plug_connected','服务商')}{n('sparkle','模型')}{n('edit','代写')}</div>'''
    a=lambda l,t,s,x:f'<div class="sr"><span class="at">{l}</span><div class="sp"><div class="m" style="line-height:17px">{t}</div><div class="h2 t">{s}</div></div>{x}{ic("chevron_right","regular","width:12px;height:12px;color:var(--faint)")}</div>'
    ok=f'<span class="r g6 x soft">{gl("done",13)}可以使用</span>'
    pg=f'''<div class="pane">{top([],0,'',True)}<div class="page" style="padding-top:30px"><h1>Agent</h1><div class="soft" style="margin:1px 0 18px">由你自己安装和登录，mia 接触不到你的登录信息。</div><div class="grp">{a('C','Claude Code','2.1.357 · /usr/bin/claude',ok)}{a('X','Codex','0.180.0 · /usr/bin/codex',ok)}{a('π','Pi','没有找到 pi','<span class="bt" style="height:24px">怎样安装</span>')}{a('A','Antigravity','1.6.3 · /usr/bin/agy',ok)}</div><div class="r g6" style="margin-top:12px"><span class="bt p">{ic('add')}添加 agent</span><span class="bt">再找一次</span></div>
<div class="m" style="font-size:13.5px;margin:30px 0 9px">新会话</div><div class="grp"><div class="sr"><div class="sp"><div>交给谁</div><div class="h2">新的 bot 和会话从它开始</div></div><span class="bt">Claude Code{ic('chevron_down','regular','width:12px;height:12px')}</span></div><div class="sr"><div class="sp"><div>显示方式</div><div class="h2">聊天是 mia 的界面，终端是 agent 自带的界面</div></div>{seg('聊天','终端')}</div><div class="sr"><div class="sp"><div>空闲时结束会话</div><div class="h2">之后可以接着说，什么都不会丢</div></div><span class="sw"></span></div></div></div></div>'''
    return frame(left,f'<div class="stage">{pg}</div>')
def start():
    c=lambda k,t,d,x:f'<div class="tile" style="flex:1;padding:16px">{mk(k,26)}<div class="m" style="font-size:13px;margin-top:13px">{t}</div><div class="soft x" style="margin-top:3px;line-height:18px;height:54px">{d}</div><div class="xx faint" style="margin-top:8px">{x}</div></div>'
    pg=f'''<div class="pane">{top([],0,'',True)}<div style="flex:1;display:flex;flex-direction:column;justify-content:center;width:660px;margin:0 auto;padding-bottom:54px"><div class="r" style="gap:14px;margin-bottom:22px">{"".join(mk(k,24) for k in "abfdcghi")}</div><div style="font-size:22px;line-height:32px;font-weight:600;letter-spacing:-.015em">今天做点什么？</div><div class="soft" style="font-size:13px;margin:2px 0 18px">写下来，挑一个 agent，马上开始。</div>{box("比如：把结算页改成两栏，手机上还是一栏","Claude Code · Opus · high")}<div class="x faint" style="margin:14px 2px 9px">或者请一个 bot，长期替你管一摊事</div><div class="r g10" style="align-items:stretch">{c('a','写代码','接下事情，分给几个 worker 一起做，做完来问你要不要合并。','每件事一个分支')}{c('b','审查','盯着每个新的 PR，把问题说清楚，也说哪里做得好。','有新 PR 就开始')}{c('d','写文档','代码变了，文档跟着变。每周说一次改了哪些。','每周一早上')}</div></div></div>'''
    return frame(side('','',0,True),f'<div class="stage">{pg}</div>')
SC=dict(work=work,split=split,inbox=inbox,overview=overview,settings=settings,start=start)
SH=glob.glob(os.path.expanduser('~/.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))[0]
