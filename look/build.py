import re,sys,subprocess,os,glob
S=os.path.dirname(os.path.abspath(__file__))
FL=S+'/fluent/package/icons'
def ic(n,w='regular',c='',st=''):
    z=16 if 's' in c.split() else 20
    for zz in (z,20,24,16):
        f=f'{FL}/{n}_{zz}_{w}.svg'
        if os.path.exists(f): break
    s=open(f).read(); vb=re.search(r'viewBox="([^"]+)"',s)[1]
    return f'<svg class="i {c}" style="{st}" viewBox="{vb}">'+re.sub(r'fill="#[0-9A-Fa-f]+"','',re.search(r'<svg[^>]*>(.*)</svg>',s,re.S)[1])+'</svg>'
G=dict(a=('#4FE0B0','#0B8F86'),b=('#FFC766','#EE7A36'),c=('#A3AEFF','#5459EA'),d=('#FFA3D3','#BF4DC6'),e=('#C9E274','#55A03A'),f=('#7CDCF7','#1F7FD3'))
MID=dict(a='#2BC59B',b='#F7A24B',c='#7F88F6',d='#E37BCD',e='#93C456',f='#4BB0E6')
NAME=dict(a='阿青',b='老白',c='小雨',d='文档员',e='扫地僧',f='北斗')
def sh(k):
    w='#fff'
    return dict(
a=''.join(f'<ellipse cx="16" cy="11.300" rx="3.900" ry="6" fill="{w}" opacity=".62" transform="rotate({r} 16 16)"/>' for r in (0,72,144,216,288))+f'<circle cx="16" cy="16" r="2.300" fill="{w}"/>',
b=f'<circle cx="12.700" cy="16" r="6.300" fill="{w}" opacity=".92"/><circle cx="19.700" cy="16" r="6.300" fill="{w}" opacity=".5"/>',
c=f'<path d="M7.500 19.500c0-4.700 3.800-8.500 8.500-8.500s8.500 3.800 8.500 8.500" stroke="{w}" stroke-width="2.700" fill="none" stroke-linecap="round" opacity=".5"/><path d="M11.600 20.500a4.400 4.400 0 0 1 8.800 0" stroke="{w}" stroke-width="2.700" fill="none" stroke-linecap="round"/>',
d=f'<path d="M16 7.300 24.200 16 16 24.700Z" fill="{w}" opacity=".5"/><path d="M16 7.300 7.800 16 16 24.700Z" fill="{w}" opacity=".94"/>',
e=f'<path d="M20.600 19.900A7.600 7.600 0 1 1 14.300 8.500a6.300 6.300 0 0 0 6.300 11.400Z" fill="{w}" opacity=".94"/><circle cx="21.300" cy="11.700" r="2.100" fill="{w}" opacity=".6"/>',
f=f'<path d="M16 6.600c.9 5.300 3.200 8.200 9 9.400-5.800 1.200-8.100 4.100-9 9.400-.9-5.300-3.200-8.200-9-9.400 5.800-1.200 8.100-4.100 9-9.400Z" fill="{w}" opacity=".95"/>',
mia=f'<path d="M8.200 21.500v-6.200a3.900 3.900 0 0 1 7.800 0v6.200m0-6.200a3.900 3.900 0 0 1 7.800 0v6.200" stroke="{w}" stroke-width="3" fill="none" stroke-linecap="round" stroke-linejoin="round"/>')[k]
G=dict(a=('#5FF0BC','#12B39A','#0A6E93'),b=('#FFD873','#FB923C','#D9486A'),c=('#B3BCFF','#6D73F5','#5A35C9'),d=('#FFB0D8','#DC5FCB','#7F3FD6'),e=('#DCEB7A','#72B843','#1E8461'),f=('#8CE9FA','#2F9BEA','#3E55D8'))
MID['f']='#3FA9EE'
def em(k,z,rad=None):
    g=('#FFA07E','#F0562F','#B8245C') if k=='mia' else G[k]; rad=rad or round(z*.31)
    return f'<span class="em" style="width:{z}px;height:{z}px;border-radius:{rad}px;background:radial-gradient(110% 80% at 20% 4%,rgba(255,255,255,.42),transparent 56%),linear-gradient(150deg,{g[0]},{g[1]} 52%,{g[2]})"><svg viewBox="0 0 32 32">{sh(k)}</svg></span>'
# State signs: each has its own shape, so that colour is never alone.
def gl(s,z=16):
    a=dict(work='<circle cx="8" cy="8" r="5.600" fill="none" stroke="var(--amb)" stroke-width="2" opacity=".32"/><path d="M8 2.400A5.600 5.600 0 0 1 12.850 10.800" fill="none" stroke="var(--amb)" stroke-width="2" stroke-linecap="round"/>',
    need='<circle cx="8" cy="8" r="6.600" fill="var(--sig)"/><path d="M8 4.700v3.800" stroke="var(--onc)" stroke-width="1.700" stroke-linecap="round"/><circle cx="8" cy="11.100" r="1" fill="var(--onc)"/>',
    done='<circle cx="8" cy="8" r="6.600" fill="var(--grn)"/><path d="m5.200 8.200 2 2 3.700-4.100" fill="none" stroke="var(--sheet)" stroke-width="1.700" stroke-linecap="round" stroke-linejoin="round"/>',
    plan='<circle cx="8" cy="8" r="5.800" fill="none" stroke="var(--faint)" stroke-width="1.600" stroke-dasharray="2.400 2.150"/>',
    wait='<circle cx="8" cy="8" r="5.800" fill="none" stroke="var(--blue)" stroke-width="1.700"/><path d="M8 5.100V8l1.900 1.300" fill="none" stroke="var(--blue)" stroke-width="1.600" stroke-linecap="round" stroke-linejoin="round"/>')[s]
    return f'<svg class="gl" style="width:{z}px;height:{z}px" viewBox="0 0 16 16">{a}</svg>'
AG=dict(C=('#F0A07C','#C9552B'),X=('#7C8A99','#2B323B'),P=('#A99BFF','#5F45E0'),A=('#7FDCF7','#2272D6'))
def ag(k,z=18): return f'<span class="ag" style="width:{z}px;height:{z}px;border-radius:{round(z*.31)}px;font-size:{round(z*.56)}px;background:linear-gradient(150deg,{AG[k][0]},{AG[k][1]});box-shadow:inset 0 1px 0 rgba(255,255,255,.35)">{dict(P="π").get(k,k)}</span>'
def who(k,z,st=None):
    x=''; q=max(13,round(z*.38))
    if st: x=f'<span style="position:absolute;right:-4px;bottom:-4px;width:{q+3}px;height:{q+3}px;border-radius:50%;background:var(--badge,var(--sheet));display:grid;place-items:center">{gl(st,q)}</span>'
    return f'<span class="wrap" style="width:{z}px;height:{z}px">{em(k,z)}{x}</span>'
def ti(i,c,w='filled'): 
    m=dict(blue=('--bt','--blue'),amber=('--at','--amber'),green=('--gt','--green'),violet=('--vt','--violet'),coral=('--ct','--coral'),cyan=('--cyt','--cyan'))[c]
    return f'<span class="ti" style="background:var({m[0]});color:var({m[1]})">{ic(i,w,"s")}</span>'
def big_ti(i,a,b,z=38): return f'<span class="ag" style="width:{z}px;height:{z}px;border-radius:{round(z*.31)}px;background:radial-gradient(110% 80% at 20% 4%,rgba(255,255,255,.4),transparent 56%),linear-gradient(150deg,{a},{b});box-shadow:inset 0 1px 0 rgba(255,255,255,.4),0 6px 14px -6px {b}">{ic(i,"filled")}</span>'
def me(z): return f'<span class="em" style="width:{z}px;height:{z}px;border-radius:50%;background:linear-gradient(150deg,#8792AE,#454E6B);display:grid;place-items:center;color:#fff;font-weight:640;font-size:{round(z*.42)}px">林</span>'
def nm(k): return f'color-mix(in oklab,{MID[k]} var(--nm),var(--nb))'
def rail(on,start=False):
    g=lambda k,i,n='':f'<div class="g {"on" if on==k else ""}">{ic(i,"filled" if on==k else "regular")}{n}</div>'
    return f'<div class="rail">{em("mia",36,12)}<div style="height:10px"></div>{g("work","home")}{g("in","mail_inbox","" if start else "<i class=n>2</i>")}{g("all","grid")}{g("msg","chat_multiple")}{g("auto","clock")}{g("proj","folder")}<div class="sp"></div>{g("bell","alert")}{g("set","settings")}<div style="height:4px"></div>{me(30)}</div>'
def bar(lay=1):
    L=lambda n,k:f'<span class="ib {"on" if lay==k else ""}">{ic(n,"filled" if lay==k else "regular")}</span>'
    return f'<div class="bar"><span class="ib">{ic("panel_left")}</span><span class="ib">{ic("arrow_left")}</span><span class="ib" style="opacity:.45">{ic("arrow_right")}</span><span class="sp"></span><div class="find">{ic("search","regular","s")}<span class="sp">搜索，或者说要做什么</span><span class="x">Ctrl K</span></div><span class="sp"></span>{L("square",1)}{L("layout_column_two",2)}{L("layout_column_one_third_right",3)}{L("grid",4)}<span style="width:12px"></span><span class="ib">{ic("subtract","regular","s")}</span><span class="ib">{ic("maximize","regular","s")}</span><span class="ib">{ic("dismiss","regular","s")}</span></div>'
def bot(k,st,line,x='',on=False,b=False): return f'<div class="bot {"on" if on else ""}" style="--h:{MID[k]};--badge:var(--ground)">{who(k,40,st)}<div class="sp"><div class="r"><span class="t sp {"b" if on or b else "m"}" style="font-size:14.5px;line-height:20px">{NAME[k]}</span><span class="x faint">{x}</span></div><div class="t {"" if b else "soft"}" style="font-size:12.5px;line-height:18px;{"color:var(--coral);font-weight:560" if b else ""}">{line}</div></div></div>'
def kid(a,t,x,on=False): return f'<div class="kid {"on" if on else ""}">{a}<span class="t sp">{t}</span><span class="x faint">{x}</span></div>'
USE=f'''<div class="use"><div class="r"><span class="m sp">今天 1.2M token</span><span class="ib" style="width:24px;height:24px;margin:-4px -4px -4px 0">{ic("pause","regular","s")}</span></div><div class="stack"><i style="flex:62;background:linear-gradient(90deg,#F0A07C,#D9653B)"></i><i style="flex:27;background:linear-gradient(90deg,#8E9BAA,#5C6875)"></i><i style="flex:11;background:linear-gradient(90deg,#A99BFF,#6E57E8)"></i></div><div class="r g12 x faint"><span class="r g4"><i style="width:7px;height:7px;border-radius:2px;background:#E07F57"></i>Claude Code</span><span class="r g4"><i style="width:7px;height:7px;border-radius:2px;background:#75828F"></i>Codex</span><span class="r g4"><i style="width:7px;height:7px;border-radius:2px;background:#8B79F0"></i>Pi</span></div></div>'''
def proj(l,c,t): return f'<div class="kid" style="padding-left:9px;height:34px;color:var(--ink)"><span class="ag" style="width:20px;height:20px;border-radius:6px;font-size:9.5px;background:linear-gradient(150deg,{c})">{l}</span><span class="t sp m">{t}</span></div>'
def lst(sel='a',kidon=0):
    s=lambda k:sel==k
    kids=f'{kid(ic("home","filled" if kidon==1 else "regular","s"),"主会话","2 分",kidon==1)}{kid(gl("work")+ag("C",16),"补四字节表情的测试","4 分",kidon==2)}{kid(gl("work")+ag("X",16),"给读取端的错误命名","9 分")}{kid(gl("done")+ag("P",16),"复现丢字的问题","21 分")}'
    return f'''<div class="list"><div class="title"><h1>工作</h1><div class="soft" style="font-size:13px">5 个在忙，2 件事等你</div></div>
<div class="cat"><span class="sp">Bot</span>{ic("add","regular","s")}</div>
{bot("a","need","合并到 main 吗？","2 分",s("a"),True)}{kids if s("a") else ""}{bot("b","work","正在看 PR 214","6 分",s("b"))}{bot("f","work","正在比较两个版本的日志","1 分",s("f"))}{bot("d","need","可以运行这条命令吗？","刚刚",s("d"),True)}{bot("c",None,"CI 通过以后发布 0.9","1 时",s("c"))}
<div class="cat" style="margin-top:8px"><span class="sp">项目</span>{ic("add","regular","s")}</div>{proj("SW","#6FA0FF,#3557DA","shop-web")}{kid(gl("work")+ag("A",16),"结算页改成两栏","12 分")}{USE}</div>'''
def tabs(ts,on=0,x=''): return f'<div class="tabs">'+''.join(f'<span class="tab {"on" if i==on else ""}">{a}<span class="t">{t}</span>{ic("dismiss","regular","s") if i==on else ""}</span>' for i,(a,t) in enumerate(ts))+f'<span class="ib">{ic("add","regular","s")}</span><span class="sp"></span>{x}</div>'
seg=lambda a,b,n=0:f'<span class="seg"><b class="{"on" if n==0 else ""}">{a}</b><b class="{"on" if n==1 else ""}">{b}</b></span>'
more=f'<span class="ib">{ic("split_vertical","regular","s")}</span><span class="ib">{ic("more_horizontal")}</span>'
pill=lambda a,t:f'<span class="pill">{a}{t}</span>'
act=lambda i,c,t:f'<div class="act2">{ti(i,c)}{t}</div>'
fold=lambda t:f'<div class="fold">{t}{ic("chevron_right","regular","s")}</div>'
def cmp(p,model,a='C',busy=True): return f'<div class="cmp"><div class="in">{p}</div><div class="br"><span class="ib">{ic("add")}</span><span class="pick">{ic("shield_checkmark","regular","s")}先问再做</span><span class="sp"></span><span class="pick">{ag(a,18)}{model}{ic("chevron_down","regular","s")}</span><span class="go">{ic("stop" if busy else "arrow_up","filled","s" if busy else "")}</span></div></div>'
under=lambda *x:'<div class="under">'+''.join(f'<span class="r g4">{ic(i,"regular","s")}{t}</span>' for i,t in x)+'</div>'
DIFF=f'''<div class="dc"><div class="h">{ti("document_text","blue")}<span class="mono t sp" style="font-size:12.5px">src/stream/decoder.rs</span><span class="m" style="color:var(--green)">+3</span><span class="m" style="color:var(--red)">−1</span></div><div style="padding:6px 0">
<div class="dl"><u>41</u><s> </s><span><span class="k">pub fn</span> <span class="f">feed</span>(&amp;<span class="k">mut</span> self, bytes: &amp;[<span class="y">u8</span>]) -&gt; <span class="y">String</span> {{</span></div>
<div class="dl d"><u>42</u><s>−</s><span>    <span class="y">String</span>::<span class="f">from_utf8_lossy</span>(bytes).<span class="f">into_owned</span>()</span></div>
<div class="dl a"><u>42</u><s>+</s><span>    self.tail.<span class="f">extend_from_slice</span>(bytes);</span></div>
<div class="dl a"><u>43</u><s>+</s><span>    <span class="k">let</span> whole = <span class="f">complete_prefix</span>(&amp;self.tail);</span></div>
<div class="dl a"><u>44</u><s>+</s><span>    <span class="y">String</span>::<span class="f">from_utf8_lossy</span>(&amp;self.tail.<span class="f">drain</span>(..whole))</span></div></div></div>'''
def home_talk(): return f'''<div class="talk"><div class="col">
<div class="me" style="margin:0 0 16px auto">昨晚有什么要紧的吗？明天要发版</div>
<div class="tx" style="margin-bottom:16px">没有拦着发版的。小雨在等 CI，通过就能打标签。</div>
{act("clock","violet",'<span>自动化</span><span class="m" style="color:var(--ink)">早上的问题汇总</span><span class="faint x">9:00</span>')}
<div class="tx">夜里来了 3 个新问题，都不急。最值得先看的是流式输出偶尔丢字，已经有 4 个人提到。</div>
<div class="me" style="margin:18px 0 16px auto">先修丢字这个，别的排到后面</div>
{fold("用了 48 秒")}
<div class="tx" style="margin-top:6px">复现了：四字节的 emoji 正好被切在两块数据之间时，<span class="code">Decoder::feed</span> 会丢掉前半个字符。</div>
<div style="margin-top:8px">{act("task_list_square_ltr","amber",f"<span>开始了</span>{pill(gl('work'),'修复流式解码器')}")}{act("bot","cyan",f"<span>交给</span>{pill(ag('C',15),'补四字节表情的测试')}<span>和</span>{pill(ag('X',15),'给读取端的错误命名')}")}</div>
<div style="margin-top:8px">{fold("用了 6 分 12 秒")}</div>
<div class="tx" style="margin:6px 0 12px">修好了。没收完的字节现在留到下一块再解码，新的测试在每个位置都切了一次。</div>
{DIFF}
<div style="margin-top:10px">{act("question_circle","coral",f"<span>在等你决定</span>{pill(gl('need'),'现在合并到 main 吗？')}")}</div>
</div></div><div class="col" style="padding-top:10px">{cmp("跟阿青说点什么，@ 提到别人，/ 用命令","Opus · high",busy=False)}{under(("folder","shop-web"),("branch","fix/decoder"))}</div>'''
def panel():
    it=lambda s,t,x,c='':f'<div class="it">{gl(s)}<span class="t sp {c}">{t}</span><span class="x faint">{x}</span></div>'
    gr=lambda t,n,c:f'<div class="r g8" style="height:30px;padding:0 8px;margin-top:8px"><span class="b" style="font-size:12.5px;color:var({c[1]})">{t}</span><span class="cnt" style="background:var({c[0]});color:var({c[1]})">{n}</span></div>'
    g=G['a']
    return f'''<div class="pane"><div class="banner" style="background:radial-gradient(70% 130% at 12% 0,rgba(255,255,255,.4),transparent 66%),linear-gradient(112deg,{g[0]},{g[1]} 48%,{g[2]})"><svg viewBox="0 0 32 32" style="position:absolute;right:-14px;top:-42px;width:172px;height:172px;opacity:.34">{sh("a")}</svg><span class="r g4" style="position:absolute;right:10px;top:10px;color:#fff"><span class="ib" style="color:#fff;background:rgba(5,40,60,.26)">{ic("settings","regular","s")}</span><span class="ib" style="color:#fff;background:rgba(5,40,60,.26)">{ic("more_horizontal","regular","s")}</span></span></div>
<div style="padding:0 14px;margin-top:-26px;position:relative"><span style="display:block;width:56px;border-radius:18px;box-shadow:0 0 0 4px var(--sheet)">{em("a",56,18)}</span><div style="font-size:20px;line-height:27px;font-weight:680;margin-top:9px;letter-spacing:-.01em">阿青</div><div class="soft" style="font-size:13px">写代码的，记得 shop-web 的 14 条约定</div>
<div class="r" style="margin:13px 0 12px;gap:3px;box-shadow:0 1px 0 var(--line);padding-bottom:9px"><span class="tab on" style="padding:0 9px">{ic("task_list_square_ltr","filled","s")}事项</span><span class="tab" style="padding:0 9px">{ic("branch_compare","regular","s")}改动</span><span class="tab" style="padding:0 9px">{ic("folder","regular","s")}文件</span><span class="tab" style="padding:0 9px">{ic("globe","regular","s")}浏览器</span></div>
<div class="ask" style="padding:14px"><div class="r g8" style="font-size:12.5px"><span class="b" style="color:var(--coral)">等你决定</span><span class="faint sp" style="text-align:right">2 分</span></div><div class="m" style="font-size:15px;line-height:22px;margin-top:6px">现在合并到 main 吗？</div><div class="r g8 soft" style="font-size:12.5px;margin-top:7px">{ic("branch","regular","s")}fix/decoder<span class="m" style="color:var(--green)">+86</span><span class="m" style="color:var(--red)">−12</span></div><div class="r g6" style="margin-top:12px"><span class="bt c sm">合并</span><span class="bt sm">先看改动</span><span class="bt sm">再等等</span></div></div></div>
<div style="padding:4px 8px 0">{gr("进行中",2,("--at","--amber"))}{it("work","修复流式解码器","18 分")}{it("work","整理错误类型","41 分")}{gr("等别人",1,("--bt","--blue"))}{it("wait","升级到新版协议","等 CI")}{gr("打算做",2,("--sel","--soft"))}{it("plan","长回复滚动时会卡","1 天")}{it("plan","把日期换成当地时间","2 天")}{gr("做完了",14,("--gt","--green"))}{it("done","登录后回到原来的页面","3 时","soft")}</div></div>'''
def frame(on,l,b,body,start=False): return f'<div class="app">{rail(on,start)}{b}{l}{body}</div>'
def work():
    t=tabs([(em('a',18,6),'阿青'),(em('b',18,6),'检查 PR 214'),(em('f',18,6),'查超时')],0,seg('聊天','终端')+'<span style="width:4px"></span>'+more)
    return frame('work',lst('a',1),bar(1),f'<div class="stage" style="grid-template-columns:minmax(0,1fr) 336px"><div class="pane">{t}{home_talk()}</div>{panel()}</div>')
def term():
    c=lambda x,s:f'<span style="color:var({s})">{x}</span>'
    return f'''<div class="term"><div>{c('•','--faint')} <span class="soft">先看审查意见，再对着改动逐个核对。</span>

{c('•','--green')} <b style="font-weight:600">Ran</b> git diff main...pr-214 --stat
  {c('└ src/stream/reader.rs','--faint')} {c('| 88 ','--faint')}{c('++++++++','--green')}{c('---','--red')}
    {c('src/stream/writer.rs','--faint')} {c('| 41 ','--faint')}{c('+++++','--green')}{c('-','--red')}

{c('•','--violet')} <b style="font-weight:600">Explored</b>
  {c('└ Read reader.rs, writer.rs','--faint')}

{c('•','--amber')} 第 88 行：错误被吞掉了，调用方不会知道读取失败。

{c('◦ 正在看 src/stream/writer.rs','--amber')} {c('(6m 04s · esc 中断)','--faint')}

<span style="display:block;box-shadow:0 -1px 0 var(--line2);margin:4px -16px 0;padding:9px 16px 0">› <span style="display:inline-block;width:7px;height:15px;background:var(--ink);vertical-align:-3px"></span> <span class="faint">Ask Codex to do anything</span></span></div></div>'''
PL=lambda done,now,n,w=0:f'<span class="r g4" style="{"" if w else "width:100%"}">'+''.join(f'<i style="{f"width:{w}px" if w else "flex:1"};height:5px;border-radius:3px;background:{"linear-gradient(90deg,var(--grn),var(--grn))" if i<done else "linear-gradient(90deg,var(--amb),color-mix(in oklab,var(--amb) 45%,transparent))" if i==done else "var(--sel)"}"></i>' for i in range(n))+'</span>'
def split():
    left=f'''<div class="pane act">{tabs([(em('a',18,6),'补四字节表情的测试'),(em('a',18,6),'阿青')],0,seg('聊天','终端')+'<span style="width:4px"></span>'+more)}<div class="talk"><div class="col" style="padding:0 20px">
<div class="r g10" style="align-items:flex-start">{em('a',28)}<div class="sp"><div class="r g8"><span class="b" style="color:{nm('a')}">阿青</span><span class="faint x">交代任务 · 16:41</span></div><div class="tx" style="margin-top:1px">从现在的分支开始，解码器会留住没收完的字符。用四字节的 emoji 写个测试，在每个位置都切一次。</div></div></div>
<div style="height:12px"></div>{fold('用了 1 分 20 秒')}
<div style="margin:4px 0 8px">{act('document_text','blue','<span>读了</span><span class="mono" style="color:var(--ink)">decoder.rs</span><span>和</span><span class="mono" style="color:var(--ink)">tests/stream.rs</span>')}{act('search','violet','<span>搜索</span><span class="mono" style="color:var(--ink)">emoji</span><span class="faint">没有结果</span>')}{act('edit','amber','<span>新建了</span><span class="mono" style="color:var(--ink)">tests/emoji.rs</span><span class="m" style="color:var(--green)">+42</span>')}</div>
<div class="tx">还没有四字节字符的测试。我会在每个可能的位置把它切开，<span class="code">Decoder::feed</span> 每次都该给出同样的文字。</div>
<div class="card" style="margin-top:13px;padding:12px 14px"><div class="r g8" style="font-size:13px"><span class="m sp">在每个位置切开</span><span class="faint x">计划 3 / 5</span></div><div style="margin-top:9px">{PL(2,2,5)}</div></div>
<div class="dc" style="margin-top:10px"><div class="h">{ti('window_console','green')}<span class="mono t sp" style="font-size:12.5px">cargo test --test emoji</span>{gl('work')}<span class="x faint">12 秒</span></div><div class="mono soft" style="padding:8px 12px 10px 42px;line-height:19px">test splits_every_byte ... <span style="color:var(--green)">ok</span><br>test keeps_the_tail ... <span style="color:var(--green)">ok</span></div></div>
<div class="me" style="margin:16px 0 4px auto">顺便看看组合表情会不会也断开</div><div class="faint x" style="text-align:right;margin-bottom:10px">这一步做完就看</div></div></div>
<div style="padding:0 12px"><div class="live" style="padding:0 6px 9px">{gl('work')}<span>正在运行测试</span><span class="faint">4 分 12 秒</span></div>{cmp('跟这个 worker 说点什么','Opus · high')}{under(('folder','shop-web'),('branch','mia/emoji-test'))}</div></div>'''
    b=f'<div class="pane">{tabs([(em("b",18,6),"检查 PR 214")],0,seg("聊天","终端",1)+more)}{term()}</div>'
    web=f'''<div class="pane">{tabs([(ic("globe","regular","s"),"结算页"),(em("f",18,6),"查超时")],0,more)}<div class="r g4" style="height:40px;padding:0 8px;box-shadow:0 1px 0 var(--line)"><span class="ib">{ic("arrow_left","regular","s")}</span><span class="ib" style="opacity:.45">{ic("arrow_right","regular","s")}</span><span class="ib">{ic("arrow_clockwise","regular","s")}</span><div class="r g8 sp" style="height:28px;border-radius:9px;background:var(--well);box-shadow:inset 0 0 0 1px var(--line);padding:0 10px;font-size:12.5px">{ic("globe","regular","s")}localhost:3000/checkout</div><span class="r g6 x" style="padding:0 8px 0 10px">{em("f",18,6)}<span class="soft">北斗在操作</span></span><span class="bt sm">我来</span></div>
<div style="flex:1;background:#fff;color:#1b1f2b;position:relative;padding:20px 26px"><div style="font-size:19px;font-weight:680">确认订单</div><div style="display:grid;grid-template-columns:1fr 1fr;gap:12px;margin-top:14px"><div><div style="font-size:12px;color:#667">城市</div><div style="height:34px;border-radius:8px;border:1px solid #d8dbe6;padding:6px 10px;margin-top:4px">杭州</div></div><div><div style="font-size:12px;color:#667">邮编</div><div style="height:34px;border-radius:8px;border:1px solid #d8dbe6;padding:6px 10px;margin-top:4px">310000</div></div></div><div style="margin-top:16px;display:inline-block;background:#14b38a;color:#fff;font-weight:600;border-radius:9px;padding:8px 20px">付款</div><i style="position:absolute;left:56px;top:134px;width:34px;height:34px;border-radius:50%;border:2.5px solid {MID["f"]};background:rgba(63,169,238,.2)"></i></div></div>'''
    return frame('work',lst('a',2),bar(3),f'<div class="stage" style="grid-template-columns:minmax(0,1.12fr) minmax(0,1fr);grid-template-rows:minmax(0,1.08fr) minmax(0,1fr)">{left.replace("pane act","pane act",1).replace("<div class=\"pane act\">","<div class=\"pane act\" style=\"grid-row:1/3\">",1)}{b}{web}</div>')
def inbox():
    def card(k,item,q,more_,ans): return f'<div class="ask"><div class="r g10" style="--badge:var(--raise)">{em(k,34)}<div class="sp"><div class="b" style="line-height:19px">{NAME[k]}</div><div class="faint x" style="line-height:16px">{item}</div></div><span class="ib">{ic("open")}</span></div><div class="b" style="font-size:18px;line-height:26px;margin-top:13px;letter-spacing:-.005em">{q}</div>{more_}<div class="r g8" style="margin-top:15px">{ans}<span class="sp"></span><span class="ib">{ic("chat")}</span></div></div>'
    well='background:var(--well);box-shadow:inset 0 0 0 1px var(--line);border-radius:11px;'
    a=card('a','修复流式解码器 · 2 分','现在合并到 main 吗？',f'<div class="soft" style="font-size:14px;margin-top:3px">测试都过了，改动只在解码器里。</div><div class="r g10" style="margin-top:11px;{well}padding:9px 12px 9px 9px;font-size:13px">{ti("branch","violet")}<span class="m">fix/decoder</span><span class="faint">到 main</span><span class="sp"></span><span class="m" style="color:var(--green)">+86</span><span class="m" style="color:var(--red)">−12</span><span class="faint">3 个文件</span></div>','<span class="bt c">合并</span><span class="bt">先看改动</span><span class="bt">再等等</span>')
    b=card('d','更新接口文档 · 刚刚','可以运行这条命令吗？',f'<div style="margin-top:11px;{well}padding:9px 12px 10px 9px"><div class="r g10">{ti("window_console","green")}<span class="mono" style="font-size:12.5px">npm publish --access public ./docs/api</span></div><div class="soft" style="font-size:13px;margin:6px 0 0 32px">发布新的页面，发版说明里的链接才能打开。</div></div>','<span class="bt c">这次允许</span><span class="bt">以后都允许</span><span class="bt">不允许</span>')
    row=lambda k,t,s,p,x:f'<div class="r g12" style="height:60px;padding:0 14px;{"box-shadow:0 -1px 0 var(--line)" if k!="a" else ""}">{who(k,34,"work")}<div class="sp"><div class="t m" style="line-height:20px;font-size:14px">{t}</div><div class="t faint x">{s}</div></div>{p}<span class="x faint" style="width:36px;text-align:right">{x}</span></div>'
    body=f'''<div class="pane"><div style="position:absolute;left:0;right:0;top:0;height:200px;background:radial-gradient(520px 210px at 24% -8%,var(--ct),transparent 75%),radial-gradient(520px 210px at 78% -14%,var(--bt),transparent 75%)"></div><div class="page" style="position:relative"><h1>2 件事等你决定</h1><div class="soft" style="font-size:15px;margin:2px 0 20px">其他 3 件都在顺利进行。</div>{a}<div style="height:12px"></div>{b}<div class="r g8" style="margin:22px 4px 9px"><span class="b" style="font-size:14px">进行中</span><span class="cnt" style="background:var(--at);color:var(--amber)">3</span></div><div class="grp" style="--badge:var(--raise)">{row('a','补四字节表情的测试','阿青 · 正在运行 cargo test',PL(2,2,5,20),'4 分')}{row('b','检查 PR 214','老白 · 正在看 writer.rs',PL(4,4,7,13),'6 分')}{row('f','查超时','北斗 · 正在打开结算页','','1 分')}</div></div></div>'''
    return frame('in',lst(''),bar(0),f'<div class="stage">{body}</div>')
def overview():
    def tile(k,st,t,sub,body,ft,a): return f'<div class="{"ask" if st=="need" else "tile"}" style="--h:{MID[k]};--badge:var(--raise);display:flex;flex-direction:column;min-width:0;min-height:0;padding:14px"><div class="r g12">{who(k,36,st)}<div class="sp"><div class="t b" style="font-size:14.5px;line-height:19px">{t}</div><div class="r g6 faint x">{ag(a,14)}<span class="t">{sub}</span></div></div><span class="ib">{ic("arrow_maximize","regular","s")}</span></div><div style="flex:1;min-height:0;overflow:hidden;margin-top:11px">{body}</div>{ft}</div>'
    tx=lambda t:f'<div style="font-size:13.5px;line-height:21px">{t}</div>'
    lv=lambda t,x,g='work':f'<div class="live" style="margin-top:10px">{gl(g)}<span class="t sp">{t}</span><span class="faint">{x}</span></div>'
    pl=lambda t,*a:f'<div class="r g8 soft x" style="margin:10px 0 7px"><span class="t sp">{t}</span><span class="faint">{a[0]+1} / {a[2]}</span></div>{PL(*a)}'
    q=lambda t,d,x:f'<div class="b" style="font-size:15.5px;line-height:22px">{t}</div><div class="soft t" style="font-size:13px;margin-top:2px">{d}</div>{x}'
    out=lambda *l:'<div class="mono soft" style="margin-top:9px;background:var(--well);box-shadow:inset 0 0 0 1px var(--line);border-radius:9px;padding:6px 10px;font-size:11.5px;line-height:18px">'+'<br>'.join(l)+'</div>'
    ok='<span style="color:var(--green)">ok</span>'
    c=[tile('a','need','修复流式解码器','阿青',q('现在合并到 main 吗？','测试都过了，改动只在解码器里。',f'<div class="r g8 soft" style="margin-top:7px;font-size:12.5px">{ic("branch","regular","s")}fix/decoder<span class="m" style="color:var(--green)">+86</span><span class="m" style="color:var(--red)">−12</span></div>'),'<div class="r g6"><span class="bt c sm">合并</span><span class="bt sm">先看改动</span><span class="bt sm">再等等</span></div>','C'),
    tile('d','need','更新接口文档','文档员',q('可以运行这条命令吗？','发布新的页面，链接才能打开。',out('npm publish ./docs/api')),'<div class="r g6"><span class="bt c sm">这次允许</span><span class="bt sm">以后都允许</span><span class="bt sm">不允许</span></div>','C'),
    tile('a','work','补四字节表情的测试','阿青 的 worker',tx('我会在每个可能的位置把它切开。')+pl('在每个位置切开',2,2,5)+out(f'test splits_every_byte ... {ok}',f'test keeps_the_tail ... {ok}'),lv('正在运行 cargo test','4 分'),'C'),
    tile('b','work','检查 PR 214','老白 · 终端',tx('第 88 行：错误被吞掉了，调用方不会知道读取失败。')+pl('看 writer.rs',4,4,7),lv('正在看 src/stream/writer.rs','6 分'),'X'),
    tile('f','work','查超时','北斗',tx('超时都集中在 03:10 之后，那时刚好发过一版。我去比一下两个版本的连接池设置。'),lv('正在打开 localhost:3000/checkout','1 分'),'P'),
    tile('a','work','给读取端的错误命名','阿青 的 worker',f'<div style="margin-top:-5px">{act("edit","amber","<span>改了</span><span class=mono style=color:var(--ink)>reader.rs</span><span class=m style=color:var(--green)>+31</span>")}{act("edit","amber","<span>改了</span><span class=mono style=color:var(--ink)>error.rs</span><span class=m style=color:var(--green)>+18</span>")}</div>'+tx('读取失败和内容不完整现在是两种错误了。'),lv('正在运行 cargo clippy','9 分'),'X'),
    tile('f','work','结算页改成两栏','你的会话 · shop-web',tx('两栏在 960 以下会并成一栏，付款按钮始终看得见。')+pl('调整手机上的间距',3,3,4),lv('正在改 checkout.css','12 分'),'A').replace(em('f',36),big_ti('code','#6FA0FF','#3557DA',36)),
    tile('c','wait','发布 0.9','小雨',tx('变更日志写好了，标签也打好了。CI 通过以后我就发布。'),lv('等 CI 通过','1 小时','wait'),'C'),
    f'<div style="border-radius:16px;box-shadow:inset 0 0 0 1.5px var(--line2);display:grid;place-content:center;justify-items:center;gap:9px;color:var(--soft)">{ic("add")}<span class="m">再开始一件</span></div>']
    hd=f'<div class="r g12" style="padding:16px 22px 13px"><div class="sp"><div style="font-size:23px;line-height:31px;font-weight:700;letter-spacing:-.015em">总览</div><div class="soft">5 个在忙，2 个等你，1 个等 CI</div></div>{seg("全部 8","等你 2")}</div>'
    return frame('all',lst(''),bar(0),f'<div class="stage"><div class="pane">{hd}<div style="flex:1;min-height:0;display:grid;grid-template-columns:repeat(3,minmax(0,1fr));grid-template-rows:repeat(3,minmax(0,1fr));gap:12px;padding:0 20px 20px">{"".join(c)}</div></div></div>')
def settings():
    n=lambda i,t,c,on=False:f'<div class="kid {"on" if on else ""}" style="padding-left:8px;height:38px;font-size:13.5px">{ti(i,c)}<span class="sp">{t}</span></div>'
    left=f'''<div class="list"><div class="title"><h1>设置</h1></div><div class="bot" style="margin-bottom:6px">{me(40)}<div class="sp"><div class="b" style="font-size:14.5px">林</div><div class="faint x">名字和头像</div></div></div><div class="cat">mia</div>{n('color','外观和语言','violet')}{n('alert','通知','amber')}{n('keyboard','快捷键','blue')}<div class="cat" style="margin-top:8px">Agent</div>{n('bot','Agent','cyan',True)}{n('gauge','用量和上限','green')}{n('globe','浏览器','blue')}<div class="cat" style="margin-top:8px">mia 自己用的 AI</div>{n('plug_connected','服务商','cyan')}{n('sparkle','模型','violet')}{n('edit','代写','amber')}</div>'''
    a=lambda l,t,s,x:f'<div class="sr">{ag(l,38)}<div class="sp"><div class="b" style="font-size:14.5px">{t}</div><div class="h2 t">{s}</div></div>{x}<span class="faint">{ic("chevron_right","regular","s")}</span></div>'
    ok=f'<span class="r g6 x" style="color:var(--green);background:var(--gt);border-radius:8px;padding:4px 9px 4px 6px;font-weight:580">{gl("done",14)}可以使用</span>'
    pg=f'''<div class="pane"><div style="position:absolute;left:0;right:0;top:0;height:200px;background:radial-gradient(560px 210px at 30% -10%,var(--cyt),transparent 75%),radial-gradient(520px 210px at 80% -14%,var(--vt),transparent 75%)"></div><div class="page" style="position:relative"><h1>Agent</h1><div class="soft" style="font-size:15px;margin:2px 0 20px">由你自己安装和登录，mia 接触不到你的登录信息。</div><div class="grp">{a('C','Claude Code','2.1.357 · /usr/bin/claude',ok)}{a('X','Codex','0.180.0 · /usr/bin/codex',ok)}{a('P','Pi','没有找到 pi','<span class="bt sm">怎样安装</span>')}{a('A','Antigravity','1.6.3 · /usr/bin/agy',ok)}</div><div class="r g8" style="margin-top:13px"><span class="bt p">{ic('add','regular','s')}添加 agent</span><span class="bt">再找一次</span></div>
<div class="b" style="font-size:16px;margin:30px 0 10px">新会话</div><div class="grp"><div class="sr"><div class="sp"><div class="m">交给谁</div><div class="h2">新的 bot 和会话从它开始</div></div><span class="bt sm">{ag('C',16)}Claude Code{ic('chevron_down','regular','s')}</span></div><div class="sr"><div class="sp"><div class="m">显示方式</div><div class="h2">聊天是 mia 的界面，终端是 agent 自带的界面</div></div>{seg('聊天','终端')}</div><div class="sr"><div class="sp"><div class="m">空闲时结束会话</div><div class="h2">之后可以接着说，什么都不会丢</div></div><span class="sw"></span></div></div></div></div>'''
    return frame('set',left,bar(0),f'<div class="stage">{pg}</div>')
def start():
    c=lambda i,a,b,t,d,x,col:f'<div class="card" style="flex:1;padding:18px">{big_ti(i,a,b,42)}<div class="b" style="font-size:16px;margin-top:14px">{t}</div><div class="soft" style="font-size:13.5px;line-height:21px;margin-top:3px;height:63px">{d}</div><div class="r g6 m" style="font-size:12.5px;margin-top:10px;color:var({col})">{x}</div></div>'
    empty=f'''<div class="list"><div class="title"><h1>工作</h1><div class="soft" style="font-size:13px">还没有人在忙</div></div><div class="cat"><span class="sp">Bot</span>{ic("add","regular","s")}</div><div class="bot"><span style="width:40px;height:40px;border-radius:12px;box-shadow:inset 0 0 0 1.5px var(--line2);display:grid;place-items:center;color:var(--soft)">{ic("add")}</span><div><div class="m">新的 bot</div><div class="faint x">起个名字就能用</div></div></div><div class="cat" style="margin-top:8px"><span class="sp">项目</span>{ic("add","regular","s")}</div>{proj("SW","#6FA0FF,#3557DA","shop-web")}</div>'''
    pg=f'''<div class="pane" style="justify-content:center"><div style="position:absolute;inset:0;background:radial-gradient(640px 320px at 26% 0,var(--bt),transparent 74%),radial-gradient(560px 320px at 82% 6%,var(--ct),transparent 72%),radial-gradient(700px 300px at 50% 108%,var(--cyt),transparent 72%)"></div><div style="width:820px;margin:0 auto;position:relative;padding-bottom:20px"><div class="r" style="margin-bottom:18px">{em('mia',58,18)}</div><div style="font-size:33px;line-height:43px;font-weight:720;letter-spacing:-.025em">今天做点什么？</div><div class="soft" style="font-size:16px;margin:4px 0 24px">写下来，挑一个 agent，马上开始。</div>{cmp("比如：把结算页改成两栏，手机上还是一栏","Opus · high",busy=False)}<div class="r g8" style="margin:26px 2px 11px"><span class="b" style="font-size:14px">或者请一个 bot，长期替你管一摊事</span></div><div class="r g12" style="align-items:stretch">{c('code','#6C8BFF','#3A45DE','写代码','接下事情，分给几个 worker 一起做，做完来问你要不要合并。',ic('branch','regular','s')+'每件事一个分支','--blue')}{c('search','#FFBE62','#EE6A35','审查','盯着每个新的 PR，把问题说清楚，也说哪里做得好。',ic('clock','regular','s')+'有新 PR 就开始','--amber')}{c('book','#C59BFF','#7A3FE0','写文档','代码变了，文档跟着变。每周说一次改了哪些。',ic('clock','regular','s')+'每周一早上','--violet')}</div></div></div>'''
    return frame('work',empty,bar(1),f'<div class="stage">{pg}</div>',True)
SC=dict(work=work,split=split,inbox=inbox,overview=overview,settings=settings,start=start)
SH=glob.glob(os.path.expanduser('~/.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))[0]
if __name__=='__main__':
    jobs=[]
    for n in sys.argv[1:] or SC:
        for th_ in ('light','dark'):
            f=f'{S}/out/{n}-{th_}.html'; open(f,'w').write(f'<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="../style.css"></head><body class="{th_}">{SC[n]()}</body></html>')
            jobs.append(subprocess.Popen([SH,'--no-sandbox','--allow-file-access-from-files','--hide-scrollbars','--force-device-scale-factor=2','--window-size=1440,880',f'--screenshot={S}/out/{n}-{th_}.png','file://'+f],stderr=subprocess.DEVNULL,stdout=subprocess.DEVNULL))
    for j in jobs: j.wait()
