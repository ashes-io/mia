import re
c=open('style.css').read()
def L(h): 
    v=[int(h[i:i+2],16)/255 for i in(1,3,5)]; v=[x/12.92 if x<=.04045 else((x+.055)/1.055)**2.4 for x in v]; return .2126*v[0]+.7152*v[1]+.0722*v[2]
def R(a,b): a,b=sorted((L(a),L(b)),reverse=True); return(a+.05)/(b+.05)
for t in('light','dark'):
    b=c[c.index('.'+t+'{'):]; b=b[:b.index('}')]; V=dict(re.findall(r'--(\w+):(#[0-9A-Fa-f]{6})',b)); n=0; low=[]
    P=[(x,s) for x in('ink','soft','faint') for s in('ground','sheet','raise','well','me','sel','psel','hov')]+[(x,s) for x in('blue','coral','green','violet','red','cyan') for s in('sheet','raise','well')]+[(x,s) for x in('ink','faint','blue','green','violet','cyan') for s in('add',)]+[(x,'del') for x in('ink','faint','blue','red','violet','cyan')]+[('onm','main'),('blue','drop')]
    for a,s in P:
        n+=1; r=R(V[a],V[s]); 
        if r<4.5: low.append(f'{a}/{s} {r:.2f}')
    print(t,n,'pairs, below 4.5:',low); print('  signs on card:',{k:round(R(V[k],V['raise']),1) for k in('sig','amb','grn','cy','vio','blue')}); print('  layers:',{k:V[k] for k in('ground','sheet','raise','well')})
