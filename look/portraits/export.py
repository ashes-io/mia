import os,re,sys; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); import more
NAMES=dict(qing='headphones',dou='star',wen='pencil',bai='elder',yu='raincoat',xun='beanie',ding='straw-hat',zhang='suit',gong='goggles',juan='curls',sha='headscarf',chu='chef',ning='hairband',tie='red-beard',mo='witch',yuan='astronaut',chuan='captain',tao='twin-tails',tan='detective',he='turban',lan='flower',po='pearls',peng='mohawk',yi='doctor',redpanda='red-panda')
out=sys.argv[1]
for d,ks in(('people',more.PEOPLE),('animals',more.ANIMALS)):
    for size,z in(('portrait',64),('small',24)):
        os.makedirs(f'{out}/{d}/{size}',exist_ok=True)
        for k in ks:
            more.A.n=0; s=more.pic(k,z); s=re.sub(r'<svg width="\d+" height="\d+" viewBox="([^"]+)" style="[^"]*">',r'<svg xmlns="http://www.w3.org/2000/svg" viewBox="\1">',s,count=1)
            open(f'{out}/{d}/{size}/{NAMES.get(k,k)}.svg','w').write(s+'\n')
