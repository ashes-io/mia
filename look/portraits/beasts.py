from manga import *
HEAD='M50 23C66 23 78 32 81 46C82 51.500 84.500 55.500 90 58.500C86 60 84 61.500 83 64C85.500 65.500 87 68 87.500 71.500C82 71 78.500 72 76 74.500C69 82 60 86.500 50 86.500C40 86.500 31 82 24 74.500C21.500 72 18 71 12.500 71.500C13 68 14.500 65.500 17 64C16 61.500 14 60 10 58.500C15.500 55.500 18 51.500 19 46C22 32 34 23 50 23Z'
ROUND='M50 21C68 21 83 34 84 54C85 73 70 86.500 50 86.500C30 86.500 15 73 16 54C17 34 32 21 50 21Z'
two=lambda g:g+f'<g transform="matrix(-1 0 0 1 100 0)">{g}</g>'
def ear(a,d,c,sh,inner,ic,isx=''): return two(a.cel(d,c,sh,-1.500,-2)+f'<path d="{inner}" fill="{ic}"/>'+isx)
def eyes(a,c,kind='open',k=1.100,y=0): return f'<g transform="translate(50 {57+y}) scale({k}) translate(-50 -58)">{a.eyes(c,kind,False)}</g>'
def nose(c='#3A2436',y=0): return f'<g transform="translate(0 {y})"><path d="M45.500 67C47 65.300 53 65.300 54.500 67C54.500 69.600 52 71.600 50 72C48 71.600 45.500 69.600 45.500 67Z" fill="{c}" stroke="{INK}" stroke-width="1.200" stroke-linejoin="round"/><path d="M47.500 67.600C48.500 67 49.800 66.900 50.800 67.100" stroke="#fff" stroke-width="1" stroke-linecap="round" fill="none" opacity=".85"/></g>'
def mouth(open_=False,y=0):
    o=f'<path d="M45.800 76.300C47.500 77 49 76.400 50 75C51 76.400 52.500 77 54.200 76.300C54 80 52 82 50 82C48 82 46 80 45.800 76.300Z" fill="#8E1F37" stroke="{INK}" stroke-width="1.100" stroke-linejoin="round"/><path d="M47.600 80.200C49 79 51 79 52.400 80.200C51.600 81.400 50.800 81.900 50 81.900C49.200 81.900 48.400 81.400 47.600 80.200Z" fill="#FF8A8A"/>' if open_ else ''
    return f'<g transform="translate(0 {y})">{o}'+st('M50 72V74.500C49.500 77 46 78 43 76M50 74.500C50.500 77 54 78 57 76',1.400)+'</g>'
whisk=two(st('M24 65L11 63.500M24.500 69L12.500 71.500',1.100))
blush=lambda c='#FF7E86':two(st('M26.500 69.500L28 67M29.500 70L31 67.500',1.200,c))
def torso(a,c,sh): return a.cel('M14 106C16 92 32 82 50 82C68 82 84 92 86 106Z',c,sh)
def scarf(a,c,sh,tail=True): return a.cel('M22 82C34 92 66 92 78 82C82 86 82 92 78 95C64 103 36 103 22 95C18 92 18 86 22 82Z',c,sh,-1,-2,extra=st('M30 88C33 91 34 95 33 99M70 88C67 91 66 95 67 99',1,sh))
def cat():
    a=A(); C,D,L='#8E9CC2','#5F6C96','#C3CDE8'
    s=bg('#FFD0DC','#FF9DB8','1')+torso(a,C,D)+a.cel('M24 82C36 92 64 92 76 82L77 88C64 98 36 98 23 88Z','#EF4444','#B42323',-1,-1.500)
    s+=ear(a,'M19 48C14 35 13 22 16 9C27 12 37 18 43 27Z',C,D,'M21 38C18.500 30 18 23 19 16C26 18.500 32 22 36 27Z','#FFB3C2',st('M22 36C24 30 25 25 24.500 20',1,'#E8869C'))
    pt='<path d="M50 60C54 60 57 63 60 65C67 66 70 71 68 76C64 84 57 87 50 87C43 87 36 84 32 76C30 71 33 66 40 65C43 63 46 60 50 60Z" fill="#fff"/>'
    s+=a.cel(HEAD,C,D,extra=pt+f'<path d="M47.500 22H52.500L51 40H49ZM39 22L44 23L45 35ZM61 22L56 23L55 35Z" fill="{D}"/>'+two(f'<path d="M14 50L27 53L15 55.500Z" fill="{D}"/>')+two(st('M28 37C31 31 35 28.500 38 27.500',1.700,L)))
    return a,s+whisk+blush()+eyes(a,('#0E7A5A','#6BF0B4'))+nose('#FF8FA3')+mouth()+f'<circle cx="50" cy="93" r="4.800" fill="#FFC928" stroke="{INK}" stroke-width="1.500"/><path d="M46 92.500H54" stroke="{INK}" stroke-width="1"/>'
def fox():
    a=A(); C,D,L='#FF8A3D','#D35A12','#FFC48F'
    s=bg('#B9EBD5','#7BD2AE','2')+torso(a,C,D)+scarf(a,'#12A594','#0A6E64')
    s+=ear(a,'M20 50C11 36 9 20 13 4C27 9 38 17 45 28Z',C,D,'M21 39C17 30 16 22 18 14C26 18 33 23 37 29Z','#5A2A20',f'<path d="M13 4C17 5.500 21 7.200 24.500 9.300C22 13 16.500 16 11.800 16C11.700 12 12.100 8 13 4Z" fill="#4A2430" stroke="{INK}" stroke-width="1.700" stroke-linejoin="round"/>')
    w='<path d="M8 58C18 58 26 62 33 66C39 69 44 66 46 60C47 56 53 56 54 60C56 66 61 69 67 66C74 62 82 58 92 58L88 76L60 90H40L12 76Z" fill="#fff"/><path d="M66 90C74 84 82 74 86 62L92 60V80L70 92Z" fill="#E9D8D0"/>'
    s+=a.cel(HEAD,C,D,extra=w+two(st('M26 40C29 33 34 28.500 40 27',1.800,L)))
    return a,s+blush()+eyes(a,('#7A3B0A','#FFC24D'),'open')+two(st('M31 45C34 42.500 38 42.500 41 44',1.500,D))+nose()+mouth(True)
def owl():
    a=A(); C,D,L='#7B63D8','#4E37A6','#B7A6FF'
    H='M50 20C60 20 67 18 74 14C79 12 85 11 88 12C86 20 86 28 87 36C89 44 89 52 87 60C84 77 68 88 50 88C32 88 16 77 13 60C11 52 11 44 13 36C14 28 14 20 12 12C15 11 21 12 26 14C33 18 40 20 50 20Z'
    s=bg('#C9DAFF','#96B6FF','3')+torso(a,C,D)
    ch=''.join(st(f'M{x} {y}q3.500 4.500 7 0',1.200,D) for x,y in((32,80),(39,80),(46,80),(53,80),(60,80),(36,85),(43,85),(50,85),(57,85)))
    disc='<path d="M50 40C44 32 31 31 24 39C16 48 18 64 28 71C37 77 46 73 50 66C54 73 63 77 72 71C82 64 84 48 76 39C69 31 56 32 50 40Z" fill="#F3ECFF"/><path d="M50 66C54 73 63 77 72 71C79 66 82 58 81 50C78 62 66 69 57 64C53 62 47 62 43 64C40 66 36 66 33 65C39 74 46 73 50 66Z" fill="#CFC0F2"/>'
    s+=a.cel(H,C,D,extra=ch+disc+two(st('M18 20C20 26 21 31 20.500 36M26 19C28 24 29 28 28.500 32',1,D)+st('M35 26C41 28 46 28 50 28',1.700,L)))+st('M50 40C44 32 31 31 24 39C16 48 18 64 28 71C37 77 46 73 50 66C54 73 63 77 72 71C82 64 84 48 76 39C69 31 56 32 50 40Z',1.300)
    s+=eyes(a,('#8A4B00','#FFD23F'),'open',1.180,-2)
    g=lambda c,w:f'<g fill="none" stroke="{c}" stroke-width="{w}"><circle cx="36.800" cy="55" r="12"/><circle cx="63.200" cy="55" r="12"/><path d="M48.600 53C49.500 52.300 50.500 52.300 51.400 53"/></g>'
    return a,s+g(INK,3)+g('#FFC928',1.400)+a.cel('M50 59C54 60 56 63 55.500 66C54.500 70 52 73 50 75C48 73 45.500 70 44.500 66C44 63 46 60 50 59Z','#FFA62B','#D9760A',-1,-1.500,1.400)
def rabbit():
    a=A(); C,D='#FFFFFF','#D3DAEC'
    s=bg('#DCCBFF','#B79AFF','4')+torso(a,C,D)
    e1='M24 38C15 28 12 12 18 2C28 0 40 14 42 30Z'
    s+=a.cel(e1,C,D,-1.500,-2)+'<path d="M26 31C20 24 18 14 21 7C28 9 34 19 36 29Z" fill="#FFB3C8"/>'+a.cel('M58 30C60 14 70 2 79 4C84 5 86 10 84 15C93 14 97 24 93 36C89 42 82 42 80 36C78 32 78 28 79 24C76 28 76 32 76 38Z',C,D,-1.500,-2)+'<path d="M62.500 29C64.500 18 71 9 77 9.500C76 14 72 22 71 32Z" fill="#FFB3C8"/>'
    R='M50 25C68 25 82 37 83 55C84 74 70 86.500 50 86.500C30 86.500 16 74 17 55C18 37 32 25 50 25Z'
    s+=a.cel(R,C,D,extra=st('M44 26C46 31 46 34 45 37M51 25.500C52 30 52 34 51.500 38M57 26C57 30 57 32 56 35',1.100,'#A9B4D0'))+blush('#FF7DA0')+eyes(a,('#B01E5E','#FF8FC0'))+nose('#FF7DA0',-1)+mouth(False,-1)
    return a,s+f'<g transform="translate(28 31) rotate(-18)">'+a.cel('M0 0C-6 -7 -13 -7 -14 -2C-15 4 -8 7 0 0ZM0 0C6 -7 13 -7 14 -2C15 4 8 7 0 0Z','#7C5CFF','#4C2FD1',-1,-1.500,1.500)+f'<circle r="3" fill="#A48FFF" stroke="{INK}" stroke-width="1.400"/></g>'
def bear():
    a=A(); C,D,L='#A9683C','#74401F','#DDA071'
    s=bg('#FFDF9A','#FFC04D','5')+torso(a,C,D)+scarf(a,'#2F6BFF','#1D46BD')
    s+=two(a.cel('M16 38C7 31 8 15 20 12C31 9 38 17 38 26Z',C,D,-1.500,-2)+'<path d="M20 32C14 27 15 19 22 18C28 17 32 21 32 26Z" fill="#E8B088"/>')
    s+=a.cel(ROUND,C,D,extra='<ellipse cx="50" cy="73" rx="17" ry="12.500" fill="#F6DDC2"/><path d="M34 77C40 86 60 86 67 74C68 84 60 88 50 88C41 88 35 83 34 77Z" fill="#DDB792"/>'+two(st('M25 41C29 33 35 29 42 27.500',1.800,L)))
    return a,s+blush('#FF6F61')+eyes(a,('#3A1D10','#C07A45'),'open',1.050)+two(st('M30.500 43.500C33.500 41.500 37.500 41.500 40.500 43',1.800,D))+nose()+mouth(True)
def panda():
    a=A(); B,BS='#343A56','#1C2036'
    s=bg('#C6EDA6','#93D65E','6')+torso(a,B,BS)
    s+=two(a.cel('M17 38C7 31 8 14 20 11C31 9 38 17 38 26Z',B,BS,-1.500,-2)+st('M17 20C18 17 20.500 15.500 23 15.500',1.600,'#7782AD'))
    s+=a.cel(ROUND,'#fff','#CFD8E8',extra=two(f'<path d="M45 52C45 45 39 42 33 45C25 49 21 60 24 67C27 73 36 72 41 67C45 63 45.500 57 45 52Z" fill="{B}"/>'))+blush()
    s+=eyes(a,('#14532D','#8BE36B'),'open',.980)+nose()+mouth()
    lf=lambda t,c:f'<g transform="{t}">'+a.cel('M0 0C4 -8 14 -11 24 -8C19 1 9 5 0 0Z',c,'#3F7A0F',-.5,-2,1.500,st('M2 -.5C9 -2 15 -5 21 -7.500',.9,'#3F7A0F'))+'</g>'
    return a,s+lf('translate(58 25) rotate(-28)','#7CC92E')+lf('translate(58 26) rotate(18) scale(.85)','#A6E34F')
def shiba():
    a=A(); C,D,L='#E9A04B','#B96E1F','#FFD79C'
    s=bg('#B6DCFF','#7DBBFF','7')+torso(a,C,D)
    s+=ear(a,'M18 48C14 34 15 20 20 9C31 13 40 20 44 28Z',C,D,'M22 38C20 30 21 23 23 17C29 20 34 24 37 28Z','#FFE3C8')
    w='<path d="M8 60C18 55 28 59 36 64C42 67 45 62 46.500 56C47.500 52 52.500 52 53.500 56C55 62 58 67 64 64C72 59 82 55 92 60L88 78L60 90H40L12 78Z" fill="#fff"/><path d="M62 90C72 84 80 74 84 62L92 60V80L70 92Z" fill="#E6DDD6"/>'
    s+=a.cel(HEAD,C,D,extra=w+two(f'<ellipse cx="37" cy="41.500" rx="4.300" ry="2.800" transform="rotate(-14 37 41.500)" fill="#FFF1DC"/>'+st('M25 40C28 33 33 29 39 27',1.700,L)))
    s+=blush()+eyes(a,('#3A1D10','#B5713A'),'open',1.050,1)+nose()+mouth(True)
    return a,s+a.cel('M22 83C36 93 64 93 78 83C78 88 74 91 69 93L52 106L33 93C27 91 22 88 22 83Z','#EF4444','#B42323',-1,-1.500,extra=''.join(f'<circle cx="{x}" cy="{y}" r="1.300" fill="#FFD6D6"/>' for x,y in((36,92.500),(44,94.500),(52,95),(60,94),(67,91.500),(50,100))))
def tiger():
    a=A(); C,D,L='#FFA52E','#D9720A','#FFD98F'; K='#3A2436'
    s=bg('#FFC1AE','#FF8F70','8')+torso(a,C,D)
    s+=two(a.cel('M17 40C7 32 9 14 21 11C32 9 39 17 39 27Z',C,D,-1.500,-2)+'<path d="M21 33C15 27 16 19 23 18C29 17 33 21 33 27Z" fill="#FFE9D2"/>')
    w='<path d="M50 61C54 61 57 63 61 65C68 66 71 71 69 76C65 84 57 88 50 88C43 88 35 84 31 76C29 71 32 66 39 65C43 63 46 61 50 61Z" fill="#fff"/>'+two('<ellipse cx="38" cy="45" rx="7" ry="4" fill="#fff"/>')
    s+=a.cel(HEAD,C,D,extra=w+f'<path d="M47 21H53L51.500 41L50 44L48.500 41ZM41 28C46 30 54 30 59 28L58 31.500C53 33.500 47 33.500 42 31.500ZM43 35.500C47 37 53 37 57 35.500L56 38.500C52 40 48 40 44 38.500Z" fill="{K}"/>'+two(f'<path d="M12 45C20 45 25 47 29 50.500C23 51 18 50 13 49ZM9 57C17 56 22 58 26 61C20 62.500 14 62 9 61ZM15 71C21 68 26 68 30 69C26 72.500 21 75 17 76ZM26 27L36 37L30 36L23 32Z" fill="{K}"/>'))
    return a,s+whisk+eyes(a,('#1D6B2F','#C6F04A'),'open')+nose('#FF7E7E')+mouth(True)
def redpanda():
    a=A(); C,D,L='#D9532C','#96300F','#FF9A73'
    s=bg('#A5E8F3','#62CFE4','9')+torso(a,'#4A2430','#2C1520')
    s+=ear(a,'M17 44C7 34 8 16 18 10C30 11 40 19 43 29Z','#fff','#E3D3CC','M21 36C15 29 15 21 20 17C27 19 33 24 36 30Z','#8E2F16')
    w=two('<path d="M43 45C38 38 29 38 25 45C30 43.500 37 45 41 49ZM10 57C18 55 28 58 33 66C35 72 32 77 28 79L12 74Z" fill="#fff"/>')+'<ellipse cx="50" cy="73" rx="15.500" ry="11.500" fill="#fff"/>'+two('<path d="M33 66C35 72 33 78 29 81L36 86C38 80 38 73 35.500 67Z" fill="#96300F"/>')
    s+=a.cel(HEAD,C,D,extra=w+two(st('M30 34C33 30.500 37 28 41 27',1.800,L)))
    return a,s+blush()+eyes(a,('#3A1D10','#C07A45'),'open',1.050)+nose()+mouth()
def deer():
    a=A(); C,D,L='#C98A56','#8E5529','#EBBD91'
    s=bg('#E3EFA0','#BCD64A','A')
    an='M36 28C32 20 24 18 20 10M28.500 19C25 19 20 20 16 18M31.500 21.500C33 16 32 10 34 5'
    s+=two(st(an,6.500)+st(an,3.600,'#F2D9A8'))+torso(a,C,D)
    s+=two(a.cel('M24 46C14 48 4 43 1 33C12 28 24 31 31 38Z',C,D,-1,-2)+'<path d="M21 42.500C14 43 9 40 6.500 35.500C13 33.500 20 35 25 38.500Z" fill="#FFD3C2"/>')
    R='M50 24C66 24 78 34 79 50C80 60 74 66 69 72C64 82 58 87.500 50 87.500C42 87.500 36 82 31 72C26 66 20 60 21 50C22 34 34 24 50 24Z'
    s+=a.cel(R,C,D,extra='<path d="M50 62C58 62 64 67 64 74C62 84 56 89 50 89C44 89 38 84 36 74C36 67 42 62 50 62Z" fill="#FFF3E3"/>'+''.join(f'<ellipse cx="{x}" cy="{y}" rx="1.900" ry="1.500" fill="#FFF3E3"/>' for x,y in((44,31),(50,28.500),(56,31),(47,36),(53,36)))+two(st('M28 42C31 36 35 32 39 30',1.700,L)))
    return a,s+two(st('M27 67L28.500 64.500M30 67.500L31.500 65',1.200,'#FF7E6E'))+eyes(a,('#4A2A0C','#D39A5C'),'open',1.050)+two(st('M29.500 57L26 55.500M30 54L27.500 51.500',1.500))+nose()+mouth()+a.cel('M36 88C44 94 56 94 64 88L66 95C56 101 44 101 34 95Z','#0FA878','#0A6E50',-1,-1.500)
def penguin():
    a=A(); C,D,L='#33457F','#1D2A55','#7C93DB'
    s=bg('#BFE9FF','#80CFFA','B')+torso(a,C,D)
    s+=a.cel('M50 9C73 9 87 27 87 52C87 74 72 88 50 88C28 88 13 74 13 52C13 27 27 9 50 9Z',C,D,extra='<path d="M50 41C45 31 32 28 25 37C17 48 20 68 30 77C41 86.500 59 86.500 70 77C80 68 83 48 75 37C68 28 55 31 50 41Z" fill="#fff"/><path d="M70 77C80 68 83 48 75 37C80 52 72 72 58 78C48 82 38 81 30 77C41 86.500 59 86.500 70 77Z" fill="#CFD8E8"/>'+st('M27 27C31 20 38 15 46 13.500',2.200,L)+st('M46 10C46 16 48 21 50 24M54 10C53 16 52 20 50 24',1,D))
    s+=blush()+eyes(a,('#12305F','#6CB4FF'),'open',1.050,-1)+a.cel('M41 67C44 63 56 63 59 67C57 72 53 74.500 50 74.500C47 74.500 43 72 41 67Z','#FFA62B','#D9760A',-1,-1.500,1.500)+st('M41.500 67.200C46 69 54 69 58.500 67.200',1.100)
    return a,s+scarf(a,'#FF5A4A','#B5301D')
def frog():
    a=A(); C,D,L='#62C43B','#358417','#B9F08F'
    s=bg('#FFF0A3','#FFD84D','C')+torso(a,C,D)
    H='M50 27C54 27 58 27.500 61 28.500C62 18 68 12 76 13C86 14 91 23 88 33C87 37 86 39 85 41C89 48 91 55 90 62C88 78 72 88 50 88C28 88 12 78 10 62C9 55 11 48 15 41C14 39 13 37 12 33C9 23 14 14 24 13C32 12 38 18 39 28.500C42 27.500 46 27 50 27Z'
    s+=a.cel(H,C,D,extra='<path d="M12 66C26 74 74 74 88 66L86 90H14Z" fill="#F1FBD2"/><path d="M88 64C86 80 68 88 50 88C70 92 90 84 92 66Z" fill="#CFE3A0"/>'+two(st('M17 44C16 47 15 50 15 54',2,L))+''.join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{D}"/>' for x,y,r in((44,37,1.600),(50,34,2),(56,38,1.300))))
    g=a.grad('#7A4B00','#FFD23F')
    for x in(26,74): s+=f'<circle cx="{x}" cy="29" r="10" fill="#fff" stroke="{INK}" stroke-width="1.700"/><circle cx="{x}" cy="29.500" r="7" fill="{g}"/><circle cx="{x}" cy="29" r="4" fill="{INK}"/><circle cx="{x-2.600}" cy="26" r="2.200" fill="#fff"/><circle cx="{x+2.500}" cy="32.500" r="1.100" fill="#fff"/>'+st(f'M{x-10.500} 25C{x-7} 17.500 {x+7} 17.500 {x+10.500} 25',2.600)
    return a,s+two(st('M22 61L23.500 58.500M25.500 61.500L27 59',1.300,'#FF7E6E'))+two(f'<circle cx="46.500" cy="52" r="1" fill="{INK}"/>')+st('M21 63C31 72 42 70 50 66.500C58 70 69 72 79 63',1.800)+a.cel('M44 69C46 76 54 76 56 69C54 69 52 68 50 66.500C48 68 46 69 44 69Z','#FF8A8A','#C94A5A',-1,-1,1.200)
B=dict(cat=cat,fox=fox,owl=owl,rabbit=rabbit,bear=bear,panda=panda,shiba=shiba,tiger=tiger,redpanda=redpanda,deer=deer,penguin=penguin,frog=frog)
W.update(B)
if __name__=='__main__':
    big=190; row=lambda: ''.join('<div style="display:flex;gap:16px;align-items:center;margin-bottom:14px">'+''.join(pic(k,z) for k in ks)+'</div>' for ks in(list(B)[:6],list(B)[6:]) for z in(big,44,28,20,14))
    open(S+'/beasts.html','w').write(f'<meta charset=utf-8><body style="margin:0"><div style="background:#fff;padding:18px">{row()}</div>')
    subprocess.run([glob.glob(os.path.expanduser('~/.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))[0],'--no-sandbox','--hide-scrollbars','--force-device-scale-factor=2','--window-size=1268,790',f'--screenshot={S}/beasts.png','file://'+S+'/beasts.html'],stderr=subprocess.DEVNULL)
