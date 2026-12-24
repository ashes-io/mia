import os,re,sys; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); import more
NAMES=dict(qing='headphones',dou='star',wen='pencil',bai='elder',yu='raincoat',xun='beanie',ding='straw-hat',zhang='suit',gong='goggles',juan='curls',sha='headscarf',chu='chef',ning='hairband',tie='red-beard',mo='witch',yuan='astronaut',chuan='captain',tao='twin-tails',tan='detective',he='turban',lan='flower',po='pearls',peng='mohawk',yi='doctor',redpanda='red-panda')
sys.path.insert(0,os.path.dirname(os.path.dirname(os.path.abspath(__file__)))); import build
out=sys.argv[1]; rows=['set\tname\tground\tdots\tground in the dark\tdots in the dark\tbubble\tbar']
for d,ks in(('people',more.PEOPLE),('animals',more.ANIMALS)):
    for kind in('portrait','small','bust'): os.makedirs(f'{out}/{d}/{kind}',exist_ok=True)
    for k in ks:
        n=NAMES.get(k,k); rows.append('\t'.join((d,n)+build.tone(k)+tuple(re.findall(r'--[ua]l:(#\w+)',build.own(k)))))
        for kind,z in(('portrait',64),('small',24),('bust',96)):
            more.A.n=0; s=build.bust(k,z,'') if kind=='bust' else more.pic(k,z)
            s=re.sub(r'<svg[^>]*viewBox="([^"]+)"[^>]*>',r'<svg xmlns="http://www.w3.org/2000/svg" viewBox="\1">',s,count=1)
            open(f'{out}/{d}/{kind}/{n}.svg','w').write(s+'\n')
open(f'{out}/tones.tsv','w').write('\n'.join(rows)+'\n')
