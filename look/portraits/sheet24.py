import subprocess,glob,os,more
S=os.path.dirname(os.path.abspath(__file__))
g=lambda t,ks:f'<div style="font:500 15px sans-serif;margin:18px 4px 10px">{t}</div><div style="display:grid;grid-template-columns:repeat(8,96px);gap:14px">'+''.join(more.pic(k,96) for k in ks)+'</div><div style="display:flex;gap:9px;margin-top:14px">'+''.join(more.pic(k,27) for k in ks)+'</div>'
for th,bg,fg in(('light','#F7F8FA','#17191E'),('dark','#16171A','#F2F3F5')):
    f=S+f'/portraits-{th}'; open(f+'.html','w').write(f'<meta charset=utf-8><body style="margin:0;background:{bg};color:{fg};padding:10px 26px">{g("People",more.PEOPLE)}{g("Animals",more.ANIMALS)}')
    subprocess.run([glob.glob(os.path.expanduser('~/.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))[0],'--no-sandbox','--hide-scrollbars','--force-device-scale-factor=2','--window-size=930,900',f'--screenshot={f}.png','file://'+f+'.html'],stderr=subprocess.DEVNULL)
