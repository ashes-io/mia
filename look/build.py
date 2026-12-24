import sys,os; S=os.path.dirname(os.path.abspath(__file__)); 
import parts as V; from parts import *; import csv
bar=V.bar=lambda d,n,w='':f'<span class="pbar" style="display:block;{w}"><i style="width:{round((d+.5)*100/n)}%"></i></span>'
flat=lambda b,st='':f'<div style="{st}">{b}</div>'
MAP=dict(a='headphones',b='elder',c='raincoat',d='pencil',f='star',g='straw-hat',h='beanie',i='suit')
P='portraits'
TONES={r[1]:r for r in csv.reader(open(S+'/portraits/tones.tsv'),delimiter='\t')}
PEOPLE,ANIMALS=([k for k,r in TONES.items() if r[0]==s] for s in('people','animals'))
def art(k,role): return f'../{P}/{TONES[MAP.get(k,k)][0]}/{role}/{MAP.get(k,k)}.webp'
def pic(k,z): return f'<img class="pic" src="{art(k,"portrait" if z>=33 else "small")}" width="{z}" height="{z}" style="border-radius:{z*.24:.1f}px">'
_mk=V.mk
def mk(k,z=22): return f'<img src="../logo/mark.svg" width="{z+3}" height="{z+3}" style="display:block;flex:none">' if k=='mia' else pic(k,round(z*1.18))
V.mk=mk
import colorsys
def tone(k): return TONES[MAP.get(k,k)][2:6]
POS=dict(a='工程师',b='审查员',c='发版',d='文档',f='排查',g='整理',h='整理',i='记账')
BOT.update(d=(*BOT['d'][:2],'知夏'),g=(*BOT['g'][:2],'阿木'),h=(*BOT['h'][:2],'阿木'))
def nm_(k): return f'{BOT[k][2]}<span class=pos>（{POS[k]}）</span>'
def own(k):
    "the variables of a bot: bubble and bar, light and dark"
    a,b,c,d=tone(k); h,l,t=colorsys.rgb_to_hls(*[int(a[i:i+2],16)/255 for i in(1,3,5)]); f=lambda l,s_:'#%02X%02X%02X'%tuple(round(x*255) for x in colorsys.hls_to_rgb(h,l,s_))
    return f'--ul:{f(.905,.78)};--ud:{c};--al:{f(.43 if .1<h<.55 else .55,.78)};--ad:{a}'
def bust(k,z,x): return f'<img class="bust" src="{art(k,"bust")}" width="{z}" height="{z}" style="{x}">'
def dots(h,w=150):
    o=''
    for j in range(0,h//6+1):
        for i in range(0,w//6+1):
            x=w-i*6-(3 if j%2 else 0); y=j*6+1; q=1.900*(1-(w-x)/w)*(1-.35*y/h)
            if q>.3: o+=f'<circle cx="{x}" cy="{y}" r="{q:.2f}"/>'
    return f'<svg class="dots" width="{w}" height="{h}" fill="currentColor">{o}</svg>'
def ban(k,h,body,z,pos='right:10px',st=''):
    a,b,c,d=tone(k); return f'<div class="ban" style="height:{h}px;--bl:{a};--dl:{b};--bd:{c};--dd:{d};{st}">{dots(h)}{bust(k,h,pos)}{body}</div>'
stt2=lambda s_,t:f'<span class="r g6 x m" style="margin-right:6px;color:var(--{"coral" if s_=="need" else "soft"})">{gl(s_,14)}{t}</span>'
stt=lambda s_,t:f'<span class="st {s_}">{"" if s_=="need" else gl(s_,13)}{t}</span>'
chev=ic('chevron_down','regular','width:12px;height:12px')
card=lambda b,st='':f'<div class="card" style="{st}">{b}</div>'
def bot(k,st,line,x,on=False): return f'<div class="bot {"on" if on else ""}">{mk(k,25)}<div class="sp"><div class="t m" style="line-height:17px">{nm_(k)}</div><div class="t x {"soft" if st=="need" else "faint"}" style="line-height:16px">{line}</div></div><div class="r g6"><span class="xx faint">{x}</span>{gl(st) if st else ""}</div></div>'
def kid(a,t,x,on=False,st=''): return f'<div class="kid {"on" if on else ""}">{a}<span class="t sp">{t}</span><span class="xx faint" style="font-weight:400">{x}</span>{gl(st,13) if st else ""}</div>'
def sub_(a,t,x,on=False): return kid(a,t,x,on).replace('class="kid ','class="kid in2 ')
_gl=gl
def gl(s_,z=14):
    if s_!='fail': return _gl(s_,z)
    return f'<svg class="gl" viewBox="0 0 16 16" style="width:{z}px;height:{z}px"><circle cx="8" cy="8" r="7" fill="var(--red)"/><path d="M5.600 5.600l4.800 4.800M10.400 5.600l-4.800 4.800" stroke="var(--raise)" stroke-width="1.700" stroke-linecap="round"/></svg>'
def side(on='',sel='a',k=1,start=False,mark=()):
    n=lambda key,i,t,x='':f'<div class="nav {"on" if on==key else ""}">{ic(i,"filled" if on==key else "regular")}<span class="sp">{t}</span>{x}</div>'
    tl=lambda key,i,t,x='':f'<div class="tl {"on" if on==key else ""}"><div class="r">{ic(i,"filled" if on==key else "regular")}<span class=sp></span>{x}</div>{t}</div>'
    kids=f'<div class="kids">{kid(ic("folder","filled" if k==1 else "regular"),"shop-web","2 分",k==1,"need")}{sub_(gl("work"),"补四字节表情的测试","4 分",k==2)}{sub_(gl("work"),"给读取端的错误命名","9 分")}{kid(ic("folder"),"billing-api","刚刚",False,"work")}{sub_(gl("work"),"迁移到 Fastify","3 时")}{kid(ic("chat"),"不分项目","昨天")}</div>'
    bots=f'<div class="bot">{ic("add_circle","regular","width:24px;height:24px;color:var(--faint)")}<div><div class="m" style="line-height:16px">请一个 bot</div><div class="x faint" style="line-height:15px">起个名字就能用</div></div></div>' if start else bot('a','need','合并到 main 吗？','2 分',sel=='a')+(kids if sel=='a' else '')+bot('b','work','正在看 PR 214','6 分')+bot('f','work','正在比较两个版本的日志','1 分')+bot('d','need','可以运行这条命令吗？','刚刚')+bot('c','wait','CI 通过以后发布 0.9','1 时')
    plus=f'<span class="ib" style="width:20px;height:20px">{ic("add")}</span>'
    foot=('' if start else f'<div style="padding:0 6px 10px"><div class="r x faint" style="margin-bottom:6px"><span class="sp">今天 1.2M token</span>{ic("pause")}</div><div style="display:flex;gap:2px;height:3px"><i style="flex:62;border-radius:2px;background:#F97316"></i><i style="flex:27;border-radius:2px;background:#64748B"></i><i style="flex:11;border-radius:2px;background:#7C5CFF"></i></div></div>')+f'<div class="r g8" style="height:30px;padding:0 0 0 6px">{me(20)}<span class="sp">林</span><span class="ib">{ic("alert")}</span><span class="ib {"on" if on=="set" else ""}">{ic("settings")}</span></div>'
    return f'''<div class="side"><div class="r brand">{mk("mia",17)}<span class="b sp" style="font-size:14px;letter-spacing:-.01em">mia</span><span class="ib">{ic("panel_left")}</span></div>
<div class="find">{ic("search")}<span class="sp">搜索或吩咐</span><span class="xx">Ctrl K</span></div>
<div class="places">{n("in","mail_inbox","等你","" if start else "<span class=badge>2</span>")}{n("all","grid","总览","" if start else "<span class=n>8</span>")}{n("msg","chat_multiple","消息")}{n("auto","clock","自动化","" if start else "<span class=n>3</span>")}</div>
<div class="cat"><span class="sp">Bot</span>{plus}</div>{bots}
<div class="cat"><span class="sp">项目</span>{plus}</div>{flat(f'<div class="nav">{ic("folder")}<span class="sp">shop-web</span></div>'+("" if start else f'<div class="kids" style="padding-left:21px">{kid(gl("work"),"结算页改成两栏","12 分")}</div>'))}
<div style="margin-top:auto"></div><div class="foot">{foot}</div></div>'''
WINB='<span style="width:8px"></span>'+WIN
grip=ic('re_order_dots_vertical','regular','color:var(--line2);width:12px;margin:0 -3px 0 -4px')
def head(a,t,sub='',st='',x='',act=False,win=False,big=False,only=False):
    b=f'<span class="ib">{ic("split_vertical")}</span><span class="ib">{ic("maximize")}</span><span class="ib">{ic("dismiss")}</span>' if act and not only else f'<span class="ib">{ic("split_vertical") if only else ic("more_horizontal")}</span>'
    return f'<div class="top">{a}<span class="t ttl">{t}</span><span class="t x faint" style="flex:1">{sub}</span>{gl(st,13) if st else ""}{x}{b if not big else ""}{WINB if win else ""}</div>'
def pane(h,b,act=False,style='',k=''): return f'<div class="pane {"act" if act else ""}" style="{style};{own(k) if k else ""}">{h}{b}</div>'
def pagehead(t,sub,x=''): return f'<div class="top" style="height:52px;padding-left:18px"><span class="h1">{t}</span><span class="t faint" style="flex:1;margin:3px 0 0 4px">{sub}</span>{x}{WINB}</div>'
acts=lambda *d:'<div class="acts">'+''.join(d)+'</div>'
V.did=did
AG=dict(C='#E8703A',X='#3B4152',P='#7C5CFF',A='#2F6BFF')
ag=lambda c,z=16:f'<span class="ag" style="background:{AG[c]};width:{z}px;height:{z}px">{"π" if c=="P" else c}</span>'
def box(p,model,busy=False,ask='',u=()):
    model=ag('P' if model.startswith('Pi') else 'X' if model.startswith('Codex') else 'C')+model
    return V.box(p,model,busy,ask.replace('box-shadow:0 1px 0 var(--line)','').replace('padding:12px 13px 12px','padding:13px 14px 5px'),u)
sm=seg('聊天','终端'); smt=seg('聊天','终端',1)
def talk(): return f'''<div class="talk"><div class="col">
<div class="me">昨晚有什么要紧的吗？明天要发版</div><div style="height:12px"></div>
<div class="tx">没有拦着发版的。小雨在等 CI，通过就能打标签。</div><div style="height:14px"></div>
<div class="mark">{ic("clock","regular","width:12px;height:12px")}9:00 · 早上的问题汇总</div><div style="height:10px"></div>
<div class="tx">夜里来了 3 个新问题，都不急。最值得先看的是流式输出偶尔丢字，已经有 4 个人提到。</div><div style="height:12px"></div>
<div class="me">先修丢字这个，别的排到后面</div><div style="height:12px"></div>
{fold("用了 48 秒 · 读了 3 个文件，跑了 1 个命令")}
<div class="tx" style="margin:3px 0 9px">复现了：四字节的 emoji 正好被切在两块数据之间时，<span class="code">Decoder::feed</span> 会丢掉前半个字符。</div>
{acts(did("task_list_square_ltr","amber",f"开始了{pill(gl('work',13),'修复流式解码器')}"),did("people","cyan",f"交给{pill(gl('work',13),'补四字节表情的测试')}{pill(gl('work',13),'给读取端的错误命名')}"))}
<div style="height:12px"></div>{fold("用了 6 分 12 秒 · 改了 3 个文件，跑了 7 个命令")}
<div class="tx" style="margin:3px 0 10px">修好了。没收完的字节现在留到下一块再解码，新的测试在每个位置都切了一次。</div>{DIFF}<div style="height:14px"></div></div></div>
<div class="dock">{box("或者直接说你的想法","Claude Code · Opus · high",False,ASK,(("folder","shop-web"),("branch","fix/decoder")))}</div>'''
def panel():
    it=lambda s,t,x,more='':f'<div class="it"><div class="r">{gl(s)}<span class="t sp">{t}</span><span class="xx faint">{x}</span></div>{more}</div>'
    pl=lambda t,d,n:f'<div class="r g8 xx faint" style="margin:3px 0 1px 23px;height:auto"><span class="t">{t}</span>{bar(d,n,"flex:1;min-width:50px")}<span>{d+1}/{n}</span></div>'
    g=lambda t,n,b,up=False:f'<div class="gh"><span class="sp">{t}</span><span style="font-weight:400">{n}</span></div>'+(card(b,'padding:3px 2px') if up else flat(b))
    return f'''<div class="pane" style="{own('a')}">{top([('','事项'),('','改动'),('','文件'),('','浏览器')],0,'',True)}
<div style="padding:4px 8px 0;display:flex;flex-direction:column;gap:1px">{ban("a",82,f'<div class="on" style="padding:0 96px 0 13px"><div class="r g4"><span style="font-size:16px;font-weight:600;line-height:22px">{nm_("a")}</span></div><div class="x lo" style="line-height:16px;margin-top:1px">写代码，记得 shop-web 的约定</div></div>',98,'right:6px','margin:0 0 4px')}
{g("等你",1,it("need","修复流式解码器","2 分"),True)}{g("进行中",2,it("work","整理错误类型","41 分",pl("改写入端",2,5))+it("work","给日志加上会话编号","6 分",pl("找出所有写日志的地方",0,3)))}{g("等别人",1,it("wait","升级到新版协议","等 CI"))}{g("打算做",2,it("plan","长回复滚动时会卡","1 天")+it("plan","把日期换成当地时间","2 天"))}{g("做完了",14,it("done","登录后回到原来的页面","3 时")+it("done","复现丢字的问题","昨天")+it("done","深色模式下的链接颜色","昨天"))}{g("自动化",1,f'<div class="it"><div class="r"><span style="color:var(--faint)">{ic("clock","regular","width:14px;height:14px")}</span><span class="t sp">早上的问题汇总</span><span class="xx faint">每天 9:00</span></div></div>')}</div></div>'''
def work():
    return frame(side(),f'<div class="stage" style="grid-template-columns:minmax(0,1fr) 300px">{pane(head(mk("a",17),nm_("a"),"shop-web","",stt2("need","等你")+sm+PAN(True),True,only=True),talk(),k="a")}{panel()}</div>')
def worker(short=False): return f'''<div class="talk"><div class="col">
<div class="r g8" style="align-items:flex-start">{mk("a",19)}<div class="sp"><div class="r g8"><span class="m">阿青</span><span class="faint xx">交代任务 · 16:41</span></div><div class="tx">从现在的分支开始，用四字节的 emoji 写个测试，在每个位置都切一次。</div></div></div>
<div style="height:10px"></div>{acts(did("document_text","blue",f"读了 {code('decoder.rs')} 和 {code('tests/stream.rs')}"),did("edit","amber",f"新建了 {code('tests/emoji.rs')} {plus_(42)}"))}
<div class="tx" style="margin-top:9px">还没有四字节字符的测试。我会在每个可能的位置把它切开，<span class="code">Decoder::feed</span> 每次都该给出同样的文字。</div>
<div class="card" style="margin:10px 0;padding:8px 11px 11px"><div class="r x" style="margin-bottom:7px"><span class="sp">在每个位置切开</span><span class="faint">3 / 5</span></div>{bar(2,5)}</div>
<div class="dc"><div class="h">{wk("window_console","green")}<span class="mono sp t">cargo test --test emoji</span><span class="xx faint">12 秒</span>{gl("work",13)}</div><div class="mono soft" style="padding:7px 12px 9px 35px;line-height:18px">test splits_every_byte ... <span style="color:var(--green)">ok</span><br>test keeps_the_tail ... <span style="color:var(--green)">ok</span></div></div>
<div style="height:12px"></div><div class="me">顺便看看组合表情会不会也断开</div><div class="xx faint" style="text-align:right;margin:3px 2px 12px">这一步做完就看</div></div></div>
<div class="dock">{box("跟这个 worker 说点什么","Opus · high",True)}</div>'''
def small(k,q,a,ask): return f'<div class="talk"><div class="col"><div class="me">{q}</div><div style="height:10px"></div><div class="tx">{a}</div><div style="height:12px"></div></div></div><div class="dock">{ask}</div>'
def webp(): return f'''<div class="r g4" style="height:34px;padding:0 6px;flex:none"><span class="ib">{ic("arrow_left")}</span><span class="ib">{ic("arrow_clockwise")}</span><div class="sp t x" style="height:23px;line-height:23px;border-radius:5px;background:var(--psel);padding:0 10px">localhost:3000/checkout</div><span class="r g6 x soft" style="padding:0 6px 0 8px">{mk("f",14)}北斗在操作</span><span class="bt" style="height:26px">我来</span></div>
<div style="flex:1;background:#fff;color:#1b1f2b;position:relative;padding:16px 20px;min-height:0"><div style="font-size:15px;font-weight:600">确认订单</div><div style="display:grid;grid-template-columns:1fr 1fr;gap:12px;margin-top:10px"><div><div class="xx" style="color:#667">城市</div><div style="height:28px;border-radius:5px;border:1px solid #dfe2ea;padding:4px 10px;margin-top:3px">杭州</div></div><div><div class="xx" style="color:#667">邮编</div><div style="height:28px;border-radius:5px;border:1px solid #dfe2ea;padding:4px 10px;margin-top:3px">310000</div></div></div><div style="margin-top:12px;display:inline-block;background:#17191E;color:#fff;font-weight:500;border-radius:5px;padding:5px 18px">付款</div><i style="position:absolute;left:44px;top:103px;width:26px;height:26px;border-radius:50%;border:2px solid #2F6BFF"></i></div>'''
CMD=f'<div style="padding:12px 14px 4px"><div class="r g8">{gl("need",14)}<span class="m">可以运行这条命令吗？</span></div><div class="mono t" style="margin:7px 0 9px;background:var(--well);border-radius:7px;padding:7px 11px">npm publish --access public ./docs/api</div><div class="r g6">{answers("这次允许","以后都允许","不允许")}</div></div>'
def panes(drag=False):
    A=pane(head(mk("a",17),"补四字节表情的测试","阿青的 worker","work",sm,True),worker(),True,'grid-area:a','a')
    B=pane(head(mk("b",17),"检查 PR 214","老白 · Codex","work",smt),term(),False,'grid-area:b')
    C=pane(head(mk("f",17),"查超时","北斗","work"),webp(),False,'grid-area:c','f')
    D=pane(head(mk("d",17),"更新接口文档","知夏","need",'',False,True),small("d","接口文档跟上 0.9，页面也发出去","新的参数都写进去了，例子也重新跑过。发布以后，发版说明里的链接就能打开。",box("或者直接说你的想法","Sonnet",False,CMD)),False,'grid-area:d','d')
    E_=pane(head(ic("folder"),"结算页改成两栏","shop-web · Pi","work"),f'<div class="talk"><div class="col"><div class="tx">两栏在 960 以下会并成一栏，付款按钮始终看得见。</div><div style="height:9px"></div>{acts(did("edit","amber",f"改了 {code("checkout.css")} {plus_(24,9)}"),did("edit","amber",f"改了 {code("Checkout.tsx")} {plus_(11,4)}"))}<div style="height:12px"></div></div></div><div class="dock">{box("说点什么","Pi · high",True)}</div>',False,'grid-area:e')
    if not drag: return frame(side(k=2),f'<div class="stage" style="grid-template-columns:1.12fr 1fr .92fr;grid-template-rows:1.02fr .3fr .74fr;grid-template-areas:\'a b d\' \'a b e\' \'a c e\'">{A}{B}{D}{C}{E_}</div>')
    gh=f'<div class="float" style="left:842px;top:246px;width:330px;height:250px;display:flex;flex-direction:column">{head(mk("f",17),"查超时","北斗","work")}{webp()}</div><svg style="position:absolute;left:1006px;top:252px" width="20" height="22" viewBox="0 0 20 22"><path d="M6 9.500V4a1.500 1.500 0 0 1 3 0v4-5.500a1.500 1.500 0 0 1 3 0V8 4a1.500 1.500 0 0 1 3 0v5-3a1.500 1.500 0 0 1 3 0v7c0 4-2.500 7-6.500 7-3 0-4.500-1.200-6-4L3 11.500c-.8-1.600 1.200-2.800 2.200-1.500Z" fill="#fff" stroke="#17191E" stroke-width="1.200" stroke-linejoin="round"/></svg>'
    zone=f'<div style="grid-area:z;border-radius:10px;background:var(--drop);display:grid;place-items:center;color:var(--blue);font-weight:500"><span class="r g6">{ic("panel_right")}放在这里</span></div>'
    D2=D.replace('grid-area:d','grid-area:d'); 
    return frame(side(k=2),f'<div class="stage" style="grid-template-columns:1.12fr 1fr .92fr;grid-template-rows:1fr 1fr;grid-template-areas:\'a b d\' \'a b z\'">{A}{B}{D2}{zone}</div>{gh}')
def inbox():
    def c(k,item,q_,sub,more_,ans): return f'<div class="tile">{ban(k,48,f"<div class=on style='padding:0 14px 0 68px;display:flex;align-items:center;gap:8px'><span class=ttl style=white-space:nowrap>{nm_(k)}</span><span class='sp t x lo'>{item}</span>{ic('open')}</div>",64,"left:9px")}<div class="tb" style="padding:15px 16px 16px"><div class="r g8">{gl("need",15)}<span style="font-size:15px;line-height:21px;font-weight:600">{q_}</span></div><div class="soft" style="margin:2px 0 12px 23px">{sub}</div><div style="margin-left:23px">{more_}</div><div class="r g6" style="margin:14px 0 0 23px">{ans}<span class="sp"></span><span class="ib">{ic("chat")}</span></div></div></div>'
    w='background:var(--well);border-radius:7px;height:33px;padding:0 11px;gap:9px'
    a=c('a','修复流式解码器 · 2 分','现在合并到 main 吗？','测试都过了，改动只在解码器里。',f'<div class="r x" style="{w}">{ic("branch","regular","color:var(--vio)")}<span>fix/decoder</span><span class="faint sp">到 main</span>{plus_(86,12)}<span class="faint">3 个文件</span></div>',answers('合并','先看改动','再等等'))
    b=c('d','更新接口文档 · 刚刚','可以运行这条命令吗？','发布新的页面，发版说明里的链接才能打开。',f'<div class="r" style="{w}">{wk("window_console","green")}<span class="mono">npm publish --access public ./docs/api</span></div>',f'<span class="bt p">这次允许</span><span class="bt">以后都允许</span><span class="bt">不允许</span>')
    row=lambda k,t,s,p,x,g='work':f'<div class="sr" style="{own(k)}">{mk(k,24)}<div class="sp"><div class="t" style="line-height:17px">{t}</div><div class="t xx faint" style="line-height:16px">{s}</div></div><span style="width:200px;display:flex">{p}</span><span class="xx faint" style="width:34px;text-align:right">{x}</span>{gl(g)}</div>'
    grp=lambda t,b:f'<div class="r g6 x faint" style="margin:18px 2px 7px">{t}</div><div class="grp">{b}</div>'
    return frame(side('in',''),f'''<div class="stage"><div class="pane">{pagehead("等你","2 件事等你决定，其他都在顺利进行")}<div class="page" style="padding:16px 16px 16px"><div class="x2">{a}{b}</div>
{grp("进行中 4",row('a','补四字节表情的测试','阿青 · 正在运行 cargo test',bar(2,5),'4 分')+row('b','检查 PR 214','老白 · 正在看 writer.rs',bar(4,7),'6 分')+row('f','查超时','北斗 · 正在打开结算页','','1 分')+row('c','发布 0.9','小雨 · 等 CI 通过','','1 时','wait'))}
{grp("今天决定过的 3",row('a','先修丢字，别的排到后面','阿青 · 你说了：先修这个','','2 时','done')+row('b','PR 209 可以合并','老白 · 你选了：合并','','3 时','done')+row('d','每周一写更新说明','知夏 · 你选了：以后都允许','','5 时','done'))}</div></div></div>''')
def overview():
    def tile(k,st_,x,t,sub,body,ft):
        hd=ban(k,50,f'<div class="on" style="padding:0 11px 0 66px;display:flex;align-items:center;gap:8px"><div class="sp"><div class="t ttl" style="line-height:18px;font-size:13px">{t}</div><div class="t xx lo" style="line-height:15px">{sub}</div></div>{stt(st_,x)}</div>',66,'left:7px')
        return f'<div class="tile" style="{own(k)}">{hd}<div class="tb"><div style="flex:1;min-height:0;overflow:hidden">{body}</div><div style="padding-top:10px">{ft}</div></div></div>'
    lv=lambda t:f'<div class="x faint t">{t}</div>'
    pl=lambda t,d,n:f'<div class="r xx faint" style="margin:11px 0 6px"><span class="t sp">{t}</span><span>{d+1} / {n}</span></div>{bar(d,n)}'
    out=lambda *l:'<div class="mono soft" style="margin-top:9px;background:var(--well);border-radius:7px;padding:7px 11px;font-size:11px;line-height:17px">'+'<br>'.join(l)+'</div>'
    ok='<span style="color:var(--green)">ok</span>'; an=lambda *a:'<div class="r g6">'+''.join(f'<span class="bt {"p" if i==0 else ""}" style="height:26px;padding:0 10px">{t}</span>' for i,t in enumerate(a))+'</div>'
    q=lambda t:f'<div style="font-weight:600;font-size:13px">{t}</div>'
    c=[tile('a','need','等你','修复流式解码器','阿青 · 2 分',f'{q("现在合并到 main 吗？")}<div class="soft x" style="margin-top:3px">测试都过了，改动只在解码器里。</div><div class="r g6 x faint" style="margin-top:9px">{ic("branch")}fix/decoder {plus_(86,12)}</div>',an('合并','先看改动','再等等')),
    tile('d','need','等你','更新接口文档','知夏 · 刚刚',f'{q("可以运行这条命令吗？")}<div class="soft x" style="margin-top:3px">发布新的页面，链接才能打开。</div>{out("npm publish ./docs/api")}',an('这次允许','以后都允许','不允许')),
    tile('b','work','6 分','检查 PR 214','老白 · Codex',f'第 88 行：错误被吞掉了，调用方不会知道读取失败。{pl("看 writer.rs",4,7)}',lv('正在看 src/stream/writer.rs')),
    tile('f','work','1 分','查超时','北斗 · Claude Code','超时都集中在 03:10 之后，那时刚好发过一版。我去比一下两个版本的连接池设置。',lv('正在打开 localhost:3000/checkout')),
    tile('a','work','4 分','补四字节表情的测试','阿青的 worker',f'我会在每个可能的位置把它切开。{pl("在每个位置切开",2,5)}{out(f"test keeps_the_tail ... {ok}")}',lv('正在运行 cargo test')),
    tile('a','work','9 分','给读取端的错误命名','阿青的 worker',f'{did("edit","amber",f"改了 {code("reader.rs")} {plus_(31)}")}{did("edit","amber",f"改了 {code("error.rs")} {plus_(18)}")}<div style="margin-top:5px">读取失败和内容不完整现在是两种错误了。</div>',lv('正在运行 cargo clippy')),
    tile('c','wait','等 CI','发布 0.9','小雨 · Claude Code','变更日志写好了，标签也打好了。CI 通过以后我就发布。',lv('等了 1 小时')),
    tile('g','work','12 分','清掉用不着的依赖','阿木 · Pi',f'有三个包已经没人用了，先去掉最小的那个试试。{pl("重新编译",1,4)}',lv('正在运行 cargo build'))]
    return frame(side('all',''),f'<div class="stage"><div class="pane">{pagehead("总览","6 个在忙，2 个等你",seg("全部 8","等你 2"))}<div style="flex:1;min-height:0;display:grid;grid-template-columns:repeat(4,minmax(0,1fr));grid-auto-rows:232px;gap:12px;padding:4px 16px 16px;align-content:start">{"".join(c)}</div></div></div>')
def settings():
    n=lambda i,t,on=False:f'<div class="nav {"on" if on else ""}">{ic(i,"filled" if on else "regular")}<span class="sp">{t}</span></div>'
    left=f'''<div class="side"><div class="r brand g4"><span class="ib">{ic("arrow_left")}</span><span class="b" style="font-size:14px">设置</span></div><div class="cat">mia</div>{flat(n('person','名字和头像')+n('color','外观和语言')+n('alert','通知')+n('keyboard','快捷键'))}<div class="cat">Agent</div>{flat(n('bot','Agent',True)+n('gauge','用量和上限')+n('globe','浏览器'))}<div class="cat">mia 自己用的 AI</div>{flat(n('plug_connected','服务商')+n('sparkle','模型')+n('edit','代写'))}</div>'''
    a=lambda l,t,s,x:f'<div class="sr"><span class="at" style="background:{dict(C='#E8703A',X='#2B2F3A',A='#2F6BFF').get(l,'#7C5CFF')}">{l}</span><div class="sp"><div class="m" style="line-height:17px">{t}</div><div class="h2 t">{s}</div></div>{x}{ic("chevron_right","regular","width:12px;height:12px;color:var(--faint)")}</div>'
    ok=f'<span class="r g6 x soft">{gl("done",13)}可以使用</span>'; T=lambda t,x='':f'<div class="r m" style="height:26px;margin:0 2px 7px"><span class="sp">{t}</span>{x}</div>'
    r=lambda t,s,x:f'<div class="sr"><div class="sp"><div>{t}</div><div class="h2">{s}</div></div>{x}</div>'
    pg=f'''<div class="pane">{pagehead("Agent","由你自己安装和登录，mia 接触不到你的登录信息","")}<div class="page" style="padding:4px 16px 16px"><div class="x2" style="gap:22px 16px"><div>{T("找到的 agent",f'<span class="bt" style="height:26px;margin-right:6px">再找一次</span><span class="bt p" style="height:26px">{ic("add")}添加</span>')}<div class="grp">{a('C','Claude Code','2.1.357 · /usr/bin/claude',ok)}{a('X','Codex','0.180.0 · /usr/bin/codex',ok)}{a('π','Pi','没有找到 pi','<span class="bt" style="height:26px">怎样安装</span>')}{a('A','Antigravity','1.6.3 · /usr/bin/agy',ok)}</div></div>
<div>{T("新会话")}<div class="grp">{r("交给谁","新的 bot 和会话从它开始",f'<span class="bt">Claude Code{chev}</span>')}{r("显示方式","聊天是 mia 的界面，终端是 agent 自带的界面",sm)}{r("思考多少","想得越多越慢，用量也越大",seg("低","高"))}{r("空闲时结束会话","之后可以接着说，什么都不会丢",'<span class="sw"></span>')}</div></div>
<div>{T("动手以前")}<div class="grp">{r("改文件","只在这个 bot 的分支里",seg("直接改","先问我"))}{r("运行命令","允许过的命令不再问",seg("直接跑","先问我",1))}{r("访问网络","安装依赖、打开网页",seg("允许","先问我"))}</div></div>
<div>{T("同时做几件")}<div class="grp">{r("每个 bot 最多","再多的排队等着",f'<span class="bt">4 件{chev}</span>')}{r("全部加起来","电脑忙不过来时调小它",f'<span class="bt">8 件{chev}</span>')}{r("到上限以后","额度恢复时自动接着做",'<span class="sw"></span>')}</div></div></div></div></div>'''
    return frame(left,f'<div class="stage">{pg}</div>')
def start():
    c=lambda k,t,d,x:f'<div class="tile">{ban(k,74,f"<div class=on style='padding:0 0 0 14px'><div style='font-size:14px;font-weight:600'>{t}</div><div class='xx lo' style='margin-top:1px'>{x}</div></div>",92,"right:6px")}<div class="tb soft x" style="line-height:18px;min-height:74px">{d}</div></div>'
    crowd=''.join(bust(k,z,f'left:{x}px') for k,z,x in(('astronaut',92,0),('cat',84,70),('witch',98,134),('elder',90,214),('fox',88,286),('star',94,356)))
    pg=f'''<div class="pane">{pagehead("","")}<div style="flex:1;display:flex;flex-direction:column;justify-content:center;padding:0 18px 34px"><div style="position:relative;height:96px;display:flex;flex-direction:column;justify-content:flex-end;padding-bottom:16px"><div style="font-size:28px;line-height:38px;font-weight:600;letter-spacing:-.025em">今天做点什么？</div><div class="soft" style="font-size:13px;margin-top:2px">写下来，挑一个 agent，马上开始。</div><div class="crowd">{crowd}</div></div>{box("比如：把结算页改成两栏，手机上还是一栏","Claude Code · Opus · high")}<div class="m" style="margin:22px 2px 26px">或者请一个 bot，长期替你管一摊事</div><div style="display:grid;grid-template-columns:repeat(5,minmax(0,1fr));gap:12px">{c('a','写代码','接下事情，分给几个 worker 一起做，做完来问你要不要合并。','每件事一个分支')}{c('b','审查','盯着每个新的 PR，把问题说清楚，也说哪里做得好。','有新 PR 就开始')}{c('d','写文档','代码变了，文档跟着变。每周说一次改了哪些。','每周一早上')}{c('c','发版','写变更日志、打标签，等 CI 通过再发布。','每次发版')}{c('g','整理','清掉用不着的依赖和代码，每次只动一小块。','每天晚上')}</div></div></div>'''
    return frame(side('','',0,True),f'<div class="stage">{pg}</div>')
def messages():
    li=lambda ks,t,sub,x,on=False,g='':f'<div class="li {"on" if on else ""}"><span style="display:flex;width:44px">{"".join(f"<span style='margin-left:{0 if i==0 else -13}px;border-radius:8px;box-shadow:0 0 0 2px var(--{"raise" if on else "sheet"})'>{mk(k,22)}</span>" for i,k in enumerate(ks))}</span><div class="sp"><div class="t m" style="line-height:17px">{t}</div><div class="t x faint" style="line-height:16px">{sub}</div></div><span class="r g6 xx faint">{x}{g}</span></div>'
    say=lambda k,to,kind,x,t,more_='':f'<div class="r g10" style="align-items:flex-start;margin-bottom:16px">{mk(k,27)}<div class="sp"><div class="r g8" style="height:18px;margin-bottom:4px"><span class="m">{nm_(k)}</span>{ic("arrow_right","regular","width:12px;height:12px;color:var(--faint)")}<span class="soft">{to}</span><span class="kind">{kind}</span><span class="xx faint">{x}</span></div><div class="say">{t}{more_}</div></div></div>'
    lst=li('ab','修复流式解码器','老白：可以合并，有一处小建议','2 分',True)+li('fc','0.9 能不能发','小雨：等 CI','1 时',False,gl('wait',13))+li('da','接口文档跟上 0.9','阿青：新参数有三个','3 时')+li('bf','为什么总在 03:10 超时','北斗：我去比一下两个版本','昨天')+li('ga','清掉用不着的依赖','阿木：先去掉最小的那个','昨天')
    th=f'''<div class="r g8" style="height:30px;margin-bottom:12px"><span style="font-size:15px;font-weight:600">修复流式解码器</span><span class="faint">从你说的“先修丢字这个”开始</span></div>
<div style="margin-bottom:16px"><div class="me">先修丢字这个，别的排到后面</div><div class="xx faint" style="text-align:right;margin:4px 2px 0">你对阿青说 · 16:02</div></div>
{say("a","老白","请你看看","16:38","解码器改好了，会留住没收完的字节。帮我看看有没有漏掉的情况。",f'<div style="margin-top:7px">{pill(ic("branch","regular","color:var(--vio)"),"fix/decoder")} <span class="x" style="margin-left:6px;display:inline-flex;gap:6px">{plus_(86,12)}</span></div>')}
{say("b","阿青","回答","16:44",f"可以合并。只有一处小建议：流结束时如果还剩半个字符，<span class='code'>finish</span> 应该报错，现在是悄悄丢掉。")}
{say("a","老白","谢谢","16:46","改了，也补了测试。")}
{say("a","你","等你决定","16:47","老白看过了，测试也都过了。现在合并到 main 吗？",f'<div class="r g6" style="margin:9px 0 3px">{answers("合并","先看改动","再等等")}</div>')}'''
    return frame(side('msg',''),f'<div class="stage"><div class="pane" style="{own("a")}">{pagehead("消息","bot 之间说的话，和你说的话")}<div style="flex:1;min-height:0;display:flex"><div class="lst">{lst}</div><div style="flex:1;min-width:0;display:flex;flex-direction:column;padding:0 16px 0 14px"><div style="flex:1;min-height:0">{th}</div><div style="margin:0 -6px">{box("对大家说，或者用 @ 叫谁","发给 阿青").replace(ag("C")+"发给 阿青",mk("a",14)+"发给 阿青")}</div></div></div></div></div>')
def auto():
    li=lambda k,t,sub,x,on=False:f'<div class="li {"on" if on else ""}">{mk(k,25)}<div class="sp"><div class="t m" style="line-height:17px">{t}</div><div class="t x faint" style="line-height:16px">{sub}</div></div>{x}</div>'
    h=lambda g,d,t,x,s_="":f'<div class="sr" style="min-height:46px">{gl(g)}<span style="width:92px" class="soft">{d}</span><span class="sp t">{t}</span>{s_}<span class="xx faint" style="width:52px;text-align:right">{x}</span></div>'
    ts=lambda a,b,on:f'<div class="card" style="flex:1;padding:11px 13px;{"" if on else "background:var(--well);box-shadow:none"}"><div class="xx faint">{a}</div><div style="font-size:15px;font-weight:600;line-height:22px">{b}</div></div>'
    d=f'''<div class="r g10" style="margin-bottom:14px"><span style="font-size:15px;font-weight:600">早上的问题汇总</span><span class="sp"></span><span class="bt">{ic("play")}现在跑一次</span><span class="sw"></span></div>
{ban("a",92,'<div class="on" style="padding:0 130px 0 16px"><div style="font-size:19px;font-weight:600;line-height:27px;letter-spacing:-.01em">每个工作日早上 9:00</div><div class="lo x">阿青会醒来做这件事，做完在主会话里告诉你</div></div>',90,'right:14px','margin-top:0')}
<div class="r g8" style="margin:12px 0 20px">{ts("下一次","明天 9:00",True)}{ts("再下一次","周五 9:00",False)}{ts("然后","下周一 9:00",False)}</div>
<div class="m" style="margin:0 2px 7px">要做的事</div><div class="card" style="padding:12px 14px;font-size:13px;line-height:21px">看看夜里来了哪些新问题，把重复的合在一起，挑出最值得先看的一个，说清楚为什么。</div>
<div class="m" style="margin:20px 2px 7px">以前</div><div class="grp">{h("done","今天 9:00","3 个新问题，最值得先看的是流式输出丢字","48 秒")}{h("done","昨天 9:00","没有新问题","12 秒")}{h("stop" if False else "plan","周一 9:00","电脑没开，没有跑","")}{h("done","上周五 9:00","5 个新问题，合并了 2 个重复的","1 分")}</div>'''
    lst=li('a','早上的问题汇总','工作日 9:00 · 明天','<span class="sw" style="transform:scale(.86)"></span>',True)+li('b','有新 PR 就看一遍','有事就跑 · 6 分钟前','<span class="sw" style="transform:scale(.86)"></span>')+li('d','每周写更新说明','每周一 10:00 · 还有 5 天','<span class="sw" style="transform:scale(.86)"></span>')
    return frame(side('auto',''),f'<div class="stage"><div class="pane">{pagehead("自动化","3 件事会自己开始",f"<span class='bt p'>{ic('add')}新的自动化</span>")}<div style="flex:1;min-height:0;display:flex"><div class="lst" style="width:300px">{lst}</div><div style="flex:1;min-width:0;padding:0 16px 0 14px">{d}</div></div></div></div>')
def bot_():
    a,b,c_,d=tone('a'); rw=lambda t,s_,x:f'<div class="sr"><div class="sp"><div>{t}</div><div class="h2">{s_}</div></div>{x}</div>'
    hero=f'<div class="ban" style="height:164px;border-radius:10px;--bl:{a};--dl:{b};--bd:{c_};--dd:{d};margin-top:6px">{dots(164,330)}{bust("a",164,"left:50%;margin-left:-82px")}<span class="st" style="position:absolute;z-index:1;right:10px;top:10px;padding:0 10px;height:25px">换个样子</span></div>'
    tk=lambda t:f'<div class="m" style="margin:0 2px 7px">{t}</div>'
    fl=lambda n,t,x:f'<div class="sr" style="min-height:44px">{ic("document_text","regular","color:var(--faint)")}<span class="m">{n}</span><span class="sp t faint">{t}</span><span class="xx faint">{x}</span>{ic("chevron_right","regular","width:12px;height:12px;color:var(--faint)")}</div>'
    pg=f'''<div style="display:grid;grid-template-columns:300px minmax(0,1fr);gap:20px;padding:0 16px"><div>{hero}<div style="font-size:22px;font-weight:600;line-height:30px;margin:14px 2px 0;letter-spacing:-.015em">{nm_("a")}</div><div class="soft" style="margin:0 2px 14px">写代码，记得 shop-web 的约定</div><div class="r g6"><span class="bt p">{ic("chat")}去说话</span><span class="bt">{ic("pause")}让它歇着</span></div>
<div class="r g8" style="margin-top:20px">{"".join(f'<div class="card" style="flex:1;padding:10px 12px"><div style="font-size:18px;font-weight:600;line-height:24px">{n}</div><div class="xx faint">{t}</div></div>' for n,t in(("14","做完了"),("3","正在做"),("0.7M","今天的量")))}</div></div>
<div style="padding-top:6px">{tk("怎样工作")}<div class="grp">{rw("用哪个 agent","换了以后，新会话开始用它",f'<span class="bt">{ag("C")}Claude Code{chev}</span>')}{rw("模型","这个 agent 有的都能选",f'<span class="bt">Opus · high{chev}</span>')}{rw("动手以前","它可以自己做哪些事",seg("先问再做","改文件不问"))}{rw("同时做几件","再多的排队等着",f'<span class="bt">4 件{chev}</span>')}{rw("可以找谁帮忙","也可以被它们找",f'<span class="r" style="gap:4px">{mk("b",20)}{mk("d",20)}{mk("f",20)}</span>')}</div>
<div style="height:20px"></div>{tk("它记得的")}<div class="grp">{fl("它是谁","做事的方式，和绝不能做的事","你写的 · 3 天前")}{fl("记事","shop-web 的约定、上次说好的事","阿青写的 · 2 小时前")}{fl("你","你喜欢怎样听它说话","阿青写的 · 昨天")}</div>
<div style="height:20px"></div>{tk("会自己开始的事")}<div class="grp"><div class="sr" style="min-height:44px">{ic("clock","regular","color:var(--faint)")}<span class="sp">早上的问题汇总</span><span class="x faint">工作日 9:00</span><span class="sw"></span></div></div></div></div>'''
    return frame(side('','a',0),f'<div class="stage"><div class="pane">{pagehead("阿青的资料","改了马上算数","")}{pg}</div></div>')
def search():
    g=lambda t:f'<div class="xx faint m" style="padding:8px 10px 4px">{t}</div>'
    it=lambda a,t,s_,x,on=False:f'<div class="sr2 {"on" if on else ""}">{a}<span class="m">{t}</span><span class="faint t sp">{s_}</span>{x}</div>'
    K=lambda *k:'<span class="r" style="gap:3px">'+''.join(f'<span class="kb" style="box-shadow:none;background:var(--psel);height:18px;line-height:18px;padding:0 5px;color:var(--soft)">{x}</span>' for x in k)+'</span>'
    p=f'''<div class="float" style="left:400px;top:120px;width:640px"><div class="r g10" style="height:50px;padding:0 15px">{ic("search","regular","color:var(--faint)")}<span style="font-size:15px">解码<span style="display:inline-block;width:1.5px;height:17px;background:var(--blue);vertical-align:-3px;margin-left:1px"></span></span></div><div style="padding:0 6px 8px;border-top:1px solid var(--line)">
{g("正在进行")}{it(gl("need",15),"修复<span style='color:var(--blue)'>解码</span>器","阿青 · 等你决定要不要合并",K("↵"),True)}{it(gl("work",15),"补四字节表情的测试","阿青的 worker · 在 fix/<span>decoder</span> 上",'')}
{g("说过的话")}{it(mk("a",17),"阿青","没收完的字节现在留到下一块再<span style='color:var(--blue)'>解码</span>",'<span class="xx faint">2 分</span>')}{it(mk("b",17),"老白","可以合并。只有一处小建议：流结束时…",'<span class="xx faint">8 分</span>')}
{g("可以做的事")}{it(ic("add","regular","color:var(--soft)"),"交给阿青：解码","开始一件新的事",K("Ctrl","↵"))}{it(ic("split_vertical","regular","color:var(--soft)"),"把窗格分成两半","",K("Ctrl","&#92;"))}</div></div>'''
    return work().replace('<div class="app">','<div class="app" style="position:relative">',1)[:-6]+'<div class="veil"></div>'+p+'</div>'
def changes():
    c=lambda x,s_:f'<span style="color:var({s_})">{x}</span>'
    t=f'''<div class="term"><div>{c('✻','--sig')} <b style="font-weight:600">Claude Code</b> {c('v2.1.357','--faint')}
  {c('Opus · high · ~/shop-web','--faint')}

{c('>','--faint')} 流结束时如果还剩半个字符，报个错

{c('●','--green')} <b style="font-weight:600">Read</b>(src/stream/decoder.rs)
  {c('⎿  Read 118 lines','--faint')}

{c('●','--green')} <b style="font-weight:600">Update</b>(src/stream/decoder.rs)
  {c('⎿  Updated with 9 additions and 2 removals','--faint')}

{c('●','--ink')} finish 现在会在还有剩余字节时返回 Truncated。
  调用它的两处也跟着改了，测试在跑。

{c('✻ Testing… (1m 12s · ↓ 2.1k tokens · esc to interrupt)','--sig')}

{c('────────────────────────────────────────────────────────────────────────','--line2')}
{c('>','--ink')} <span style="display:inline-block;width:6px;height:13px;background:var(--ink);vertical-align:-2px"></span>
{c('────────────────────────────────────────────────────────────────────────','--line2')}
  {c('? for shortcuts','--faint')}</div></div><div class="under" style="padding:7px 16px 11px"><span class="r g4">{ic("folder")}shop-web</span><span class="r g4">{ic("branch")}fix/decoder</span><span class="sp"></span><span class="r g6">{ag("C",15)}Claude Code · Opus · high</span></div>'''
    f=lambda n,p,a,b_,on=False:f'<div class="sr2 {"on" if on else ""}" style="height:30px;{"background:var(--raise);box-shadow:var(--e1)" if on else ""}">{ic("document","regular","color:var(--faint)")}<span class="t">{n}</span><span class="t xx faint sp">{p}</span><span class="x r g6">{plus_(a,b_)}</span></div>'
    L=lambda k,n,x:f'<div class="dl {k}"><u>{n}</u><s>{dict(a="+",d="−").get(k," ")}</s><span>{x}</span></div>'
    df=L('','58','<span class="k">pub fn</span> <span class="f">finish</span>(self)')+L('d','59','  -&gt; <span class="y">String</span> {')+L('a','59','  -&gt; <span class="y">Result</span>&lt;<span class="y">String</span>&gt; {')+L('a','60','  <span class="k">if</span> !self.tail.<span class="f">is_empty</span>() {')+L('a','61','    <span class="k">return</span> <span class="y">Err</span>(<span class="y">Truncated</span>);')+L('a','62','  }')+L('d','60','  self.text')+L('a','63','  <span class="y">Ok</span>(self.text)')+L('','64','}')
    pn=f'''<div class="pane">{top([('','事项'),('','改动'),('','文件'),('','浏览器')],1,'',True)}<div style="padding:4px 10px;display:flex;flex-direction:column;gap:2px;flex:1;min-height:0"><div class="r g6" style="height:32px;padding:0 4px">{ic("branch","regular","color:var(--vio)")}<span class="m">fix/decoder</span><span class="faint sp">到 main</span>{plus_(95,14)}</div>{f("decoder.rs","src/stream",44,8,True)}{f("emoji.rs","tests",42,0)}{f("reader.rs","src/stream",9,6)}<div class="dc" style="margin-top:10px"><div class="h"><span class="mono sp t">src/stream/decoder.rs</span>{plus_(44,8)}</div><div style="padding:2px 0 8px;overflow:hidden">{df}</div></div><div style="margin-top:auto;padding:8px 0 6px" class="r g6"><span class="bt p">合并到 main</span><span class="bt">开个 PR</span><span class="sp"></span><span class="ib">{ic("more_horizontal")}</span></div></div></div>'''
    return frame(side(),f'<div class="stage" style="grid-template-columns:minmax(0,1fr) 340px">{pane(head(mk("a",17),nm_("a"),"shop-web","",stt2("work","工作中")+smt+PAN(True),True,only=True),t,k="a")}{pn}</div>')
def faces():
    b=work(); f=lambda k,on=False:f'<span style="border-radius:11px;padding:2px;box-shadow:{"0 0 0 2px var(--blue)" if on else "none"}">{pic(k,44)}</span>'
    g=lambda t,ks,o='':f'<div class="x faint" style="margin:10px 2px 6px">{t}</div><div style="display:grid;grid-template-columns:repeat(8,48px);gap:6px">{"".join(f(k,k==o) for k in ks)}</div>'
    pop=f'<div class="float" style="right:18px;top:92px;width:452px;padding:12px 13px 14px"><div class="r g8"><span class="m sp" style="font-size:13px">换个样子</span><span class="bt" style="height:26px">{ic("arrow_shuffle")}随便换一个</span><span class="ib">{ic("dismiss")}</span></div>{g("人物",PEOPLE,"headphones")}{g("动物",ANIMALS)}</div>'
    return b.replace('<div class="app">','<div class="app" style="position:relative">',1)[:-6]+pop+'</div>'
def portraits():
    big=lambda ks:'<div style="display:grid;grid-template-columns:repeat(12,1fr);gap:12px">'+''.join(f'<img src="{art(k,"portrait")}" style="width:100%;border-radius:24%;display:block">' for k in ks)+'</div>'
    row=lambda ks:'<div class="r" style="gap:12px;margin-top:14px">'+''.join(pic(k,24) for k in ks)+'</div>'
    return '<div style="padding:26px 30px;height:880px;box-sizing:border-box;background:var(--sheet)">'+''.join(f'<div class="h2" style="margin:{m}px 0 12px">{t}</div>{big(ks)}{row(ks)}' for t,ks,m in(('人物',PEOPLE,0),('动物',ANIMALS,34)))+'</div>'
import teams
SC=dict(portraits=portraits,**teams.pages(globals()),work=work,panes=panes,drag=lambda:panes(True),inbox=inbox,overview=overview,settings=settings,start=start,faces=faces,messages=messages,auto=auto,bot=bot_,search=search,changes=changes)
if __name__=='__main__':
    jobs=[]
    for n in sys.argv[1:] or SC:
        for th in('light','dark'):
            f=f'{S}/out/{n}-{th}.html'; open(f,'w').write(f'<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="../style.css"></head><body class="{th}" style="--bang:{"#fff" if th=="light" else "#240800"}">{SC[n]()}</body></html>')
            jobs.append(subprocess.Popen([SH,'--no-sandbox','--allow-file-access-from-files','--hide-scrollbars','--force-device-scale-factor=2','--window-size=1440,880',f'--screenshot={S}/out/{n}-{th}.png','file://'+f],stderr=subprocess.DEVNULL,stdout=subprocess.DEVNULL))
    for j in jobs: j.wait()
