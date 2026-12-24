import re,sys,subprocess,os,glob
S=os.path.dirname(os.path.abspath(__file__)); FL=glob.glob(S+'/fluent/package/icons')[0]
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
def em(k,z,rad=None):
    g=('#FF8A66','#D63A1E') if k=='mia' else G[k]; rad=rad or round(z*.31)
    return f'<span class="em" style="width:{z}px;height:{z}px;border-radius:{rad}px;background:radial-gradient(120% 90% at 22% 8%,rgba(255,255,255,.38),transparent 55%),linear-gradient(150deg,{g[0]},{g[1]})"><svg viewBox="0 0 32 32">{sh(k)}</svg></span>'
def who(k,z,st=None,bg='var(--stage)'):
    """An emblem with what its owner is doing: an arc runs round a busy one."""
    r=round(z*.31); x=''
    if st=='work':
        p=z+8; q=r+3.5
        x=f'<svg style="position:absolute;left:-4px;top:-4px;width:{p}px;height:{p}px" viewBox="0 0 {p} {p}"><rect x="1" y="1" width="{p-2}" height="{p-2}" rx="{q}" fill="none" stroke="{MID[k]}" stroke-width="1.700" opacity=".25"/><rect x="1" y="1" width="{p-2}" height="{p-2}" rx="{q}" fill="none" stroke="{MID[k]}" stroke-width="1.700" stroke-linecap="round" pathLength="100" stroke-dasharray="30 70" stroke-dashoffset="-8"/></svg>'
    if st=='need': x=f'<i class="sg" style="width:{max(9,round(z*.3))}px;height:{max(9,round(z*.3))}px;background:var(--coral);box-shadow:0 0 0 2.5px {bg}"></i>'
    return f'<span class="wrap" style="width:{z}px;height:{z}px;{"opacity:.62" if st=="rest" else ""}">{em(k,z)}{x}</span>'
def me(z): return f'<span class="em" style="width:{z}px;height:{z}px;border-radius:50%;background:linear-gradient(150deg,#5A6562,#363F3D);display:grid;place-items:center;color:#fff;font-weight:600;font-size:{round(z*.42)}px">林</span>'
def nm(k): return f'color-mix(in oklab,{MID[k]} var(--nm),var(--nb))'
def rail(on,start=False):
    g=lambda k,x,c='',n='': f'<div class="g {"on" if on==k else ""} {c}">{x}{n}</div>'
    num=lambda n:f'<i class="n" style="font-style:normal">{n}</i>'
    bots='' if start else g('a',who('a',42),'un',num(1))+g('b',who('b',42))+g('c',who('c',42))+g('d',who('d',42),'un',num(1))+g('f',who('f',42))+g('e',who('e',42,'rest'))
    return f'<div class="rail">{g("home",who("mia",42),"","" if start else num(2))}<div class="sepr"></div>{bots}<div class="add">{ic("add")}</div></div>'
def ch(i,t,x='',c=''): return f'<div class="ch {c}">{i}<span class="t sp">{t}</span>{x}</div>'
def th(k,t,x): return f'<div class="th">{em(k,16,5)}<span class="t sp">{t}</span><span class="x faint">{x}</span></div>'
def cat(t,n='',plus=False): return f'<div class="cat">{ic("chevron_down","regular","s")}<span>{t}</span><span style="opacity:.75">{n}</span><span class="sp"></span>{ic("add","regular","s") if plus else ""}</div>'
def foot(busy=True):
    top=f'''<div class="r g8" style="padding-bottom:8px;margin-bottom:7px;box-shadow:0 1px 0 var(--line)"><span class="r">{''.join(f'<span style="margin-left:{0 if i==0 else -7}px;border-radius:8px;box-shadow:0 0 0 2px var(--raise)">{em(k,22,7)}</span>' for i,k in enumerate('abf'))}</span><div class="sp" style="min-width:0"><div class="m" style="font-size:13px;line-height:16px">5 个正在工作</div><div class="faint" style="font-size:11.5px;line-height:15px">今天 1.2M token</div></div><span class="ib">{ic('pause','regular','')}</span></div>''' if busy else ''
    return f'<div class="foot">{top}<div class="r g8">{me(24)}<span class="m sp">林</span><span class="ib">{ic("alert")}<i style="position:absolute;right:6px;top:5px;width:7px;height:7px;border-radius:4px;background:var(--brand);box-shadow:0 0 0 2px var(--raise)"></i></span><span class="ib">{ic("settings")}</span></div></div>'
def room(k='a',sel=0): return f'''<div class="room"><div class="glow" style="background:radial-gradient(90% 100% at 12% -10%,{G[k][0]},transparent 70%),radial-gradient(80% 80% at 95% -20%,{G[k][1]},transparent 70%)"></div>
<div class="top"><div class="r g10">{who(k,36)}<div class="sp"><div class="b" style="font-size:16px;line-height:21px">{NAME[k]}</div><div class="soft x" style="line-height:16px">写代码的 · 3 件事在手</div></div><span class="ib">{ic('more_horizontal')}</span></div></div>
<div style="height:8px"></div>{ch(ic('home'),'主会话')}
{cat('等你决定','1')}{ch(ic('number_symbol'),'修复流式解码器','<i class="num">1</i>','un')}
{cat('进行中','2',True)}{ch(ic('number_symbol'),'补四字节表情的测试','','on')}{ch(ic('number_symbol'),'整理错误类型')}{th('a','给读取端的错误命名','9 分')}{th('a','给写入端的错误命名','2 分')}
{cat('等别人','1')}{ch(ic('number_symbol'),'升级到新版协议','<span class="x faint">等 CI</span>')}<div class="sp"></div>{foot()}</div>'''
def home(sel,start=False):
    s=lambda k:'on' if sel==k else ''; f=lambda k:'filled' if sel==k else 'regular'
    p=lambda k,st,n,a: f'<div class="r g10" style="height:44px;padding:0 10px;margin:0 8px;position:relative">{who(k,28,st,"var(--room)")}<div style="min-width:0"><div class="t m" style="line-height:18px">{n}</div><div class="t faint x" style="line-height:15px">{a}</div></div></div>'
    chats='' if start else cat('会话','',True)+p('a','work','阿青','正在运行 cargo test')+p('b','work','老白','正在看 PR 214')+p('f','work','北斗','正在查日志')+p('c','rest','小雨','等 CI 通过')
    return f'''<div class="room"><div class="top" style="padding:12px 10px 8px"><div class="r g8" style="height:32px;border-radius:9px;background:var(--sel);color:var(--faint);padding:0 9px;font-size:13px">{ic('search','regular','s')}<span class="sp">搜索或吩咐</span><span style="font-size:11.5px">Ctrl K</span></div></div>
{ch(ic('mail_inbox',f('in')),'等你','' if start else '<i class="num">2</i>',s('in'))}{ch(ic('grid',f('all')),'总览','' if start else '<span class="x faint">5</span>',s('all'))}{ch(ic('chat_multiple',f('msg')),'消息','',s('msg'))}{ch(ic('clock',f('auto')),'自动化','',s('auto'))}{ch(ic('folder',f('proj')),'项目','',s('proj'))}{chats}<div class="sp"></div>{foot(not start)}</div>'''
def strip(tabs,on=0,lay=None):
    L=lambda n,k: f'<span class="ib {"on" if lay==k else ""}">{ic(n,"filled" if lay==k else "regular")}</span>'
    return f'''<div class="strip">{''.join(f'<span class="tab {"on" if i==on else ""}">{em(k,18,6)}<span class="t">{t}</span></span>' for i,(k,t) in enumerate(tabs))}<span class="ib">{ic('add')}</span><span class="sp"></span>{L('square',1)}{L('layout_column_two',2)}{L('layout_column_one_third_right',3)}{L('grid',4)}<span style="width:10px"></span><span class="ib">{ic('subtract','regular','s')}</span><span class="ib">{ic('maximize','regular','s')}</span><span class="ib">{ic('dismiss','regular','s')}</span></div>'''
def msg(av,name,color,tag,time,body,z=34): return f'''<div class="msg">{av}<div style="flex:1;min-width:0"><div class="who"><span style="color:{color}">{name}</span>{tag}<span class="faint" style="font-size:12px;font-weight:450">{time}</span></div>{body}</div></div>'''
tag=lambda t:f'<span class="tag">{t}</span>'
chip=lambda i,t:f'<span class="chip">{ic(i,"regular","s")}{t}</span>'
def ph(k,st,t,sub,x=''): return f'<div class="ph">{who(k,24,st)}<div class="t" style="margin-left:3px"><span class="b" style="font-size:14px">{t}</span><span class="faint" style="font-size:12.5px;margin-left:8px">{sub}</span></div><span class="sp"></span>{x}</div>'
ctl=lambda: f'<span class="ib">{ic("split_vertical","regular","s")}</span><span class="ib">{ic("arrow_maximize","regular","s")}</span><span class="ib">{ic("dismiss","regular","s")}</span>'
def cmp(ph_,go='stop',model='Opus · high'): return f'''<div class="cmp"><div class="in">{ph_}</div><div class="br"><span class="ib">{ic('add')}</span><span class="pick">{ic('hand_right','regular','s')}先问再做</span><span class="sp"></span><span class="pick">{model}{ic('chevron_down','regular','s')}</span><span class="go {'off' if go=='off' else ''}">{ic({'stop':'stop','off':'send','send':'send'}[go],'filled','s')}</span></div></div>'''
slim=lambda t:f'<div class="slim"><span class="sp t">{t}</span><span class="ib">{ic("send","regular","s")}</span></div>'
typ=lambda k,t,x:f'<div class="typ" style="--h:{MID[k]}"><span class="dots"><i></i><i></i><i></i></span><span class="t">{t}</span><span class="faint">{x}</span></div>'
PLAN=lambda n,k,t,w=26:f'<div class="r g8" style="margin-top:11px;max-width:560px;font-size:13px"><span class="m">{n} / {k}</span><span class="t soft">{t}</span><span class="sp"></span><span class="r g4">'+''.join(f'<i style="width:{w}px;height:4px;border-radius:2px;background:{"var(--brand)" if i<n-1 else "color-mix(in oklab,var(--brand) 50%,var(--well2))" if i==n-1 else "var(--well2)"}"></i>' for i in range(k))+'</span></div>'
def big():
    run=f'<div class="emb"><div class="h">{ic("window_console","regular","")}<span class="mono t sp">cargo test --test emoji</span><span class="x faint">12 秒</span></div><div class="mono soft" style="padding:0 11px 10px 39px;line-height:18px;font-size:11.5px">test splits_every_byte ... ok<br>test keeps_the_tail ... ok</div></div>'
    return f'''<div class="talk">{msg(who('a',34),'阿青',nm('a'),tag('交代任务'),'16:41',f'<div class="tx">从 #12 开始，解码器会留住没收完的字符。用四字节的 emoji 写个测试，在每个位置都切一次。</div><div class="st">{ic("checkmark","regular","s")}已读</div>')}
{msg(who('a',34,'work'),'emoji 测试',nm('a'),tag('worker'),'16:42',f'<div class="r g6" style="margin-top:7px;flex-wrap:wrap">{chip("document_text","读了 2 个文件")}{chip("search","搜索 emoji")}{chip("brain","想了 8 秒")}</div><div class="tx" style="margin-top:8px">还没有四字节字符的测试。我会在每个可能的位置把它切开，<span class="code">Decoder::feed</span> 每次都该给出同样的文字，剩下的留在 <span class="code">tail</span> 里。</div>'+PLAN(3,5,'在每个位置切开')+run)}
{msg(me(34),'林','var(--ink)','','16:45',f'<div class="tx">顺便看看组合表情会不会也断开</div><div class="st">{ic("clock","regular","s")}这一步做完就看</div>')}</div>'''
def term():
    c=lambda x,s: f'<span style="color:{s}">{x}</span>'
    return f'''<div class="term"><div><span class="soft">● 先看审查意见，再对着改动逐个核对。</span>
  {c('Read','var(--brand)')} src/stream/reader.rs
  {c('└','var(--faint)')} <span class="faint">214 行</span>
  {c('Bash','var(--brand)')} git diff main...pr-214 --stat
  {c('└','var(--faint)')} <span class="faint">7 files changed, 162 insertions(+), 48 deletions(-)</span>

● 第 88 行：错误被吞掉了，调用方不会知道读取失败。

{c('✻ 正在看 src/stream/writer.rs…','#F7A24B')} <span class="faint">(6 分 · esc 中断)</span>

<span style="display:block;box-shadow:0 -1px 0 var(--line2),0 1px 0 var(--line2);margin:4px -14px 0;padding:5px 14px">❯ <span style="display:inline-block;width:7px;height:15px;background:var(--ink);vertical-align:-3px"></span></span></div></div>'''
def small(): return f'''<div class="talk">{msg(who('f',28),'北斗',nm('f'),'','16:44',f'<div class="r g6" style="margin-top:6px;flex-wrap:wrap">{chip("globe","打开了日志页")}{chip("search","搜索 timeout")}</div><div class="tx" style="font-size:14px;line-height:22px;margin-top:7px">超时都集中在 03:10 之后，那时刚好发过一版。我去比一下两个版本的连接池设置。</div>')}</div>{typ('f','正在比较 pool.toml','1 分 20 秒')}{slim('跟北斗说点什么')}'''
T=[('a','补四字节表情的测试'),('b','检查 PR 214'),('f','查超时')]
def frame(on,rm,st,body,start=False): return f'<div class="app">{rail(on,start)}{rm}<div class="main">{st}{body}</div></div>'
def split():
    a=f'<div class="pane act" style="--h:{MID["a"]};grid-row:1/3">{ph("a","work","补四字节表情的测试","shop-web · mia/emoji-test",f"""<span class="seg"><b class="on">聊天</b><b>终端</b></span><span style="width:4px"></span>{ctl()}""")}{big()}{typ("a","正在运行测试","4 分 12 秒")}{cmp("跟 emoji 测试说点什么")}</div>'
    b=f'<div class="pane">{ph("b","work","检查 PR 214","老白 · 终端",ctl())}{term()}</div>'
    c=f'<div class="pane">{ph("f","work","查超时","北斗",ctl())}{small()}</div>'
    return frame('a',room(),strip(T,0,3),f'<div class="panes" style="grid-template-columns:minmax(0,1.32fr) minmax(0,1fr);grid-template-rows:minmax(0,1fr) minmax(0,1fr)">{a}{b}{c}</div>')
def single():
    def m(k,st,n,a): return f'<div class="r g10" style="height:46px;padding:0 6px">{who(k,28,st)}<div style="min-width:0"><div class="t m" style="line-height:18px">{n}</div><div class="t faint x" style="line-height:15px">{a}</div></div></div>'
    here=f'<div style="width:232px;flex:none;padding:8px 10px;box-shadow:-1px 0 0 var(--line)"><div class="cat" style="padding:0 6px;margin-top:0">在忙 3</div>{m("a","work","emoji 测试","正在运行 cargo test")}{m("a","work","读取端","正在改 reader.rs")}{m("a","work","写入端","正在想")}<div class="cat" style="padding:0 6px">等你 1</div>{m("a","need","解码器","要不要合并到 main")}<div class="cat" style="padding:0 6px">空闲 2</div>{m("a","rest","阿青","等 worker 的结果")}{m("b","rest","老白","刚审完这个分支")}</div>'
    a=f'<div class="pane">{ph("a","work","补四字节表情的测试","shop-web · mia/emoji-test",f"""<span class="seg"><b class="on">聊天</b><b>终端</b></span><span style="width:6px"></span><span class="ib on">{ic("people","filled")}</span><span class="ib">{ic("branch_compare")}</span><span class="ib">{ic("globe")}</span><span class="ib">{ic("search")}</span>""")}<div style="flex:1;min-height:0;display:flex"><div style="flex:1;min-width:0;display:flex;flex-direction:column">{big()}{typ("a","正在运行测试","4 分 12 秒")}{cmp("跟 emoji 测试说点什么")}</div>{here}</div></div>'
    return frame('a',room(),strip(T,0,1),f'<div class="panes">{a}</div>')
def overview():
    def tile(k,st,t,sub,body,foot_): return f'<div class="pane">{ph(k,st,t,sub,f"""<span class="ib">{ic("arrow_maximize","regular","s")}</span>""")}<div style="flex:1;min-height:0;padding:12px 14px 0;overflow:hidden">{body}</div>{foot_}</div>'
    tx=lambda t:f'<div class="soft" style="font-size:13.5px;line-height:21px">{t}</div>'
    c1=tile('a','work','补四字节表情的测试','阿青',tx('还没有四字节字符的测试。我会在每个可能的位置把它切开。')+PLAN(3,5,'在每个位置切开',16),typ('a','正在运行 cargo test','4 分'))
    c2=tile('b','work','检查 PR 214','老白',tx('第 88 行：错误被吞掉了，调用方不会知道读取失败。')+PLAN(5,7,'看 writer.rs',12),typ('b','正在看 src/stream/writer.rs','6 分'))
    c3=tile('a','need','修复流式解码器','阿青',f'<div class="m" style="font-size:15px;line-height:23px">测试都过了，现在合并到 main 吗？</div><div class="r g8 soft" style="margin-top:9px;font-size:13px">{ic("branch","regular","s")}fix/decoder<span style="color:var(--brand)">+86</span><span style="color:#E0607E">−12</span></div>','<div class="r g8" style="padding:0 14px 14px"><span class="bt c">合并</span><span class="bt">先看改动</span><span class="bt">再等等</span></div>')
    c4=tile('f','work','查超时','北斗',tx('超时都集中在 03:10 之后，那时刚好发过一版。我去比一下两个版本的连接池设置。'),typ('f','正在比较 pool.toml','1 分'))
    c5=tile('a','work','给读取端的错误命名','阿青 的 worker',f'<div class="r g6" style="flex-wrap:wrap">{chip("edit","改了 reader.rs")}{chip("edit","改了 error.rs")}</div>'+f'<div style="height:9px"></div>'+tx('读取失败和内容不完整现在是两种错误了。'),typ('a','正在运行 cargo clippy','9 分'))
    c6=tile('c','rest','发布 0.9','小雨',tx('变更日志写好了，标签也打好了。CI 通过以后我就发布。'),f'<div class="typ">{ic("clock","regular","s")}等 CI 通过<span class="faint">1 小时</span></div>')
    hd=f'<div class="strip" style="padding:4px 4px 0 6px"><span class="b" style="font-size:16px">总览</span><span class="faint" style="margin-left:8px">5 个在工作，1 个等你</span><span class="sp"></span><span class="seg"><b class="on">全部</b><b>在工作</b><b>等你</b></span><span style="width:12px"></span><span class="ib">{ic("subtract","regular","s")}</span><span class="ib">{ic("maximize","regular","s")}</span><span class="ib">{ic("dismiss","regular","s")}</span></div>'
    return frame('home',home('all'),hd,f'<div class="panes" style="grid-template-columns:repeat(3,1fr);grid-template-rows:1fr 1fr">{c3}{c1}{c2}{c4}{c5}{c6}</div>')
def inbox():
    def card(k,item,q,more,ans): return f'<div class="card"><div class="r g8">{who(k,26)}<span class="b" style="color:{nm(k)}">{NAME[k]}</span><span class="faint">{item}</span></div><div class="m" style="font-size:16px;line-height:25px;margin-top:11px">{q}</div>{more}<div class="r g8" style="margin-top:14px">{ans}<span class="sp"></span><span class="ib">{ic("chat")}</span></div></div>'
    a=card('a','修复流式解码器 · 2 分','测试都过了，现在合并到 main 吗？',f'<div class="r g8 soft" style="margin-top:10px;background:var(--well);box-shadow:inset 0 0 0 1px var(--line);border-radius:9px;padding:9px 11px;font-size:13px">{ic("branch","regular","s")}fix/decoder<span class="faint">→ main</span><span class="sp"></span><span style="color:var(--brand)">+86</span><span style="color:#E0607E">−12</span><span class="faint">3 个文件</span></div>','<span class="bt c">合并</span><span class="bt">先看改动</span><span class="bt">再等等</span>')
    b=card('d','更新接口文档 · 刚刚','可以运行这条命令吗？','<div style="margin-top:10px;background:var(--well);box-shadow:inset 0 0 0 1px var(--line);border-radius:9px;padding:9px 11px"><div class="mono">npm publish --access public ./docs/api</div><div class="soft" style="font-size:13px;margin-top:4px">发布新的页面，发版说明里的链接才能打开。</div></div>','<span class="bt c">这次允许</span><span class="bt">以后都允许</span><span class="bt">不允许</span>')
    row=lambda k,st,t,s,x: f'<div class="r g12" style="height:52px;padding:0 6px">{who(k,30,st)}<div class="sp" style="min-width:0"><div class="t m" style="line-height:19px">{t}</div><div class="t faint x" style="line-height:16px">{s}</div></div>{x}</div>'
    body=f'''<div class="pane"><div style="width:680px;margin:0 auto;padding:44px 0 0"><div style="font-size:25px;font-weight:650;letter-spacing:-.012em;line-height:34px">2 件事等你决定</div><div class="soft" style="font-size:14.5px;margin-bottom:22px">其他的都在顺利进行。</div>{a}<div style="height:12px"></div>{b}<div class="cat" style="padding:0 6px;margin:24px 0 4px">进行中 3</div>{row('a','work','补四字节表情的测试','阿青 · 正在运行 cargo test','<span class="x faint">4 分</span>')}{row('b','work','检查 PR 214','老白 · 正在看 writer.rs','<span class="x faint">6 分</span>')}{row('f','work','查超时','北斗 · 正在比较 pool.toml','<span class="x faint">1 分</span>')}</div></div>'''
    return frame('home',home('in'),strip(T,-1,None),f'<div class="panes">{body}</div>')
def settings():
    n=lambda i,t,c='':ch(ic(i,'filled' if c else 'regular'),t,'',c)
    left=f'''<div class="room"><div class="top" style="padding:14px 14px 10px"><div class="r g10">{me(34)}<div><div class="b">林</div><div class="x faint">名字和头像</div></div></div></div><div class="cat">mia</div>{n('color','外观和语言')}{n('alert','通知')}{n('keyboard','快捷键')}<div class="cat">agent</div>{n('bot','agent','on')}{n('gauge','用量和上限')}{n('globe','浏览器')}<div class="cat">mia 自己用的 AI</div>{n('plug_connected','服务商')}{n('sparkle','模型')}{n('edit','代写')}</div>'''.replace('chevron','chevron')
    lg=lambda l,c:f'<span class="em" style="width:36px;height:36px;border-radius:11px;background:{c};display:grid;place-items:center;color:#fff;font-weight:650;font-size:15px">{l}</span>'
    a=lambda l,c,t,s,x:f'<div class="sr">{lg(l,c)}<div class="sp" style="min-width:0"><div class="m" style="font-size:14.5px">{t}</div><div class="h2 t">{s}</div></div>{x}<span class="faint">{ic("chevron_right","regular","s")}</span></div>'
    ok='<span class="r g6 x soft"><i style="width:7px;height:7px;border-radius:4px;background:var(--brand)"></i>可以使用</span>'
    pg=f'''<div class="pane"><div style="width:680px;margin:0 auto;padding:44px 0"><div style="font-size:25px;font-weight:650;letter-spacing:-.012em;line-height:34px">agent</div><div class="soft" style="font-size:14.5px;margin-bottom:20px">由你自己安装和登录，mia 接触不到你的登录信息。</div><div class="grp">{a('C','linear-gradient(150deg,#EE9A78,#C4572F)','Claude Code','2.1.357 · /usr/bin/claude',ok)}{a('X','linear-gradient(150deg,#667380,#262D34)','Codex','0.180.0 · /usr/bin/codex',ok)}{a('π','linear-gradient(150deg,#A3AEFF,#5459EA)','Pi','没有找到 pi','<span class="bt sm">怎样安装</span>')}{a('A','linear-gradient(150deg,#7CDCF7,#1F7FD3)','Antigravity','1.6.3 · /usr/bin/agy',ok)}</div><div class="r g8" style="margin-top:12px"><span class="bt p">{ic('add','regular','s')}添加 agent</span><span class="bt">再找一次</span></div>
<div class="m" style="font-size:15px;margin:32px 0 10px">新会话</div><div class="grp"><div class="sr"><div class="sp"><div class="m">交给谁</div><div class="h2">新的 bot 和会话从它开始</div></div><span class="bt sm">Claude Code{ic('chevron_down','regular','s')}</span></div><div class="sr"><div class="sp"><div class="m">显示方式</div><div class="h2">聊天是 mia 的界面，终端是 agent 自带的界面</div></div><span class="seg"><b class="on">聊天</b><b>终端</b></span></div><div class="sr"><div class="sp"><div class="m">空闲时结束会话</div><div class="h2">之后可以接着说，什么都不会丢</div></div><span class="sw"></span></div></div></div></div>'''
    return frame('home',left,strip(T,-1,None),f'<div class="panes">{pg}</div>')
def start():
    c=lambda k,t,d:f'<div class="card" style="flex:1;padding:0;overflow:hidden"><div style="height:84px;background:radial-gradient(70% 120% at 18% 0,rgba(255,255,255,.35),transparent 70%),linear-gradient(120deg in oklab,{G[k][0]},{G[k][1]})"></div><div style="padding:0 16px 16px;margin-top:-24px;position:relative"><span style="display:block;width:48px;border-radius:16px;box-shadow:0 0 0 3px var(--raise)">{em(k,48,15)}</span><div class="m" style="font-size:15px;margin-top:10px">{t}</div><div class="soft" style="font-size:13px;line-height:20px;margin-top:2px;height:40px">{d}</div></div></div>'
    pg=f'''<div class="pane" style="justify-content:center"><div style="width:760px;margin:0 auto;padding-bottom:30px"><div style="font-size:28px;font-weight:650;letter-spacing:-.015em;line-height:38px">从一个 bot 开始</div><div class="soft" style="font-size:15px;margin:2px 0 22px">它会记住你的项目，自己分派工作，拿不准的时候来问你。</div><div class="r g12" style="align-items:stretch">{c('a','写代码','接下事情，分给 worker，做完来问你要不要合并')}{c('b','审查','盯着每个 PR，把问题说清楚')}{c('d','写文档','代码变了，文档跟着变')}</div><div class="faint" style="font-size:13px;margin:26px 0 9px">或者直接开始一个会话</div><div class="cmp" style="margin:0"><div class="in">想做点什么？</div><div class="br"><span class="ib">{ic('add')}</span><span class="pick">{ic('folder','regular','s')}shop-web{ic('chevron_down','regular','s')}</span><span class="pick">{ic('hand_right','regular','s')}先问再做</span><span class="sp"></span><span class="pick">Claude Code · Opus{ic('chevron_down','regular','s')}</span><span class="go off">{ic('send','filled','s')}</span></div></div></div></div>'''
    return frame('home',home('in',True),strip([],-1,None),f'<div class="panes">{pg}</div>',True)
SC=dict(split=split,overview=overview,single=single,inbox=inbox,settings=settings,start=start)
SH=os.path.expanduser('~/.cache/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-linux64/chrome-headless-shell')
jobs=[]
for n in sys.argv[1:] or SC:
    for th_ in ('light','dark'):
        f=f'{S}/out/{n}-{th_}.html'; open(f,'w').write(f'<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="../style.css"></head><body class="{th_}">{SC[n]()}</body></html>')
        jobs.append(subprocess.Popen([SH,'--no-sandbox','--allow-file-access-from-files','--hide-scrollbars','--force-device-scale-factor=2','--window-size=1440,880',f'--screenshot={S}/out/{n}-{th_}.png','file://'+f],stderr=subprocess.DEVNULL,stdout=subprocess.DEVNULL))
for j in jobs: j.wait()
