import re
css=open('style.css').read()
def th(n): 
    b=re.search(r'\.'+n+r'\{(.*?)\}',css,re.S)[1]; return dict(re.findall(r'--([\w]+):([^;]+)',b))
def p(v,bg=None):
    v=v.strip()
    if v[0]=='#':
        v=v if len(v)==7 else '#'+''.join(x*2 for x in v[1:]); return tuple(int(v[i:i+2],16) for i in(1,3,5))
    a=[float(x) for x in re.findall(r'[\d.]+',v)]; return tuple(bg[i]*(1-a[3])+a[i]*a[3] for i in range(3))
def L(c): 
    f=lambda x:(x/255/12.92 if x/255<=.03928 else ((x/255+.055)/1.055)**2.4); return .2126*f(c[0])+.7152*f(c[1])+.0722*f(c[2])
def C(a,b): a,b=sorted((L(a),L(b)),reverse=True); return (a+.05)/(b+.05)
bad=0
for n in('light','dark'):
    t=th(n); g=p(t['ground']); S={'ground':g,**{'gl'+k:p(t['g'+k],g) for k in '123'},**{k:p(t[k]) for k in('sheet','raise','well')}}
    S['glass']=p(t['glass2'],S['gl1']); S['sel']=p(t['sel'],S['sheet'])
    R=[(round(C(p(t[f]),b),2),f,k) for f in ('ink','soft','faint','blue','coral','amber','green','violet','red','cyan') for k,b in S.items()]
    for f,b in(('blue','bt'),('amber','at'),('green','gt'),('violet','vt'),('coral','ct'),('red','rt'),('cyan','cyt'),('soft','ct'),('faint','ct')):
        R+=[(round(C(p(t[f]),p(t[b],p(t[s]))),2),f,b+' on '+s) for s in('sheet','raise')]
    R+=[(round(C(p(t['onb']),p(t[x])),2),'onb',x) for x in('b1','b2')]+[(round(C(p(t['onc']),p(t[x])),2),'onc',x) for x in('c1','c2')]
    R+=[(round(C(p(t[k]),p(t[d],p(t['well']))),2),k,'diff '+d) for k in('ink','faint','green','red','blue','violet','cyan') for d in('gt','rt') if (k,d) not in(('green','rt'),('red','gt'))]
    print(n,len(R),[x for x in sorted(R) if x[0]<4.5])
