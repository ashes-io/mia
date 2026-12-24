import re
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

css=open('style.css').read()
for n in('light','dark'):
    t=th(n); S={k:p(t[k]) for k in('ground','sheet','raise','well','sel','gsel','hov','glass')}
    R=[(round(C(p(t[f]),b),2),f,k) for f in('ink','soft','faint','blue','coral','green','violet','red','cyan') for k,b in S.items()]
    R+=[(round(C(p(t[f]),p(t[b])),2),f,b) for f,b in(('ink','me'),('ink','add'),('ink','del'),('faint','add'),('faint','del'),('green','add'),('red','del'),('blue','add'),('blue','del'),('violet','add'),('cyan','add'),('cyan','del'),('violet','del'),('onb','b1'),('onc','c1'))]
    print(n,len(R),[x for x in sorted(R) if x[0]<4.5])
    print('  signs',[(k,round(min(C(p(t[k]),S[s]) for s in('ground','sheet','raise')),2)) for k in('sig','amb','grn','vio','cy','b1')])
