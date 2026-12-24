from beasts import *
suit=lambda a,c,sh:a.cel('M8 104C9 92 20 87.500 38 84.500C42 91 58 91 62 84.500C80 87.500 91 92 92 104Z',c,sh)
line=lambda *d,c='#000',w=.9:''.join(st(x,w,c) for x in d)
def ning():
    a=A(); H,D,L='#FFD469','#DE9A1E','#FFF3C4'
    back='M18 50C14 22 32 8 50 8C68 8 86 22 82 50C82 68 85 84 90 100H10C15 84 18 68 18 50Z'
    fr='M24 60C18 30 32 12 50 12C68 12 82 30 76 60C75.500 72 77 82 80 92C73 84 70 70 70 52C62 54 38 54 30 52C30 70 27 84 20 92C23 82 24.500 72 24 60Z'
    s=bg('#BBD9FF','#86B9FF','n')+a.cel(back,D,'#B87408')+suit(a,'#3B82F6','#1D4FC4')+a.cel('M36 85C42 92 58 92 64 85L68 90C58 99 42 99 32 90Z','#fff','#D5DDEA',-1,-1)+a.face('a',fr)+a.blush()+a.eyes(('#1D4FC4','#7CC4FF'))+a.nose(SK['a'][1])+a.mouth()+a.cel(fr,H,D,extra=f'<path d="M27 38C32 30 40 26 50 26C60 26 68 30 73 38L70 42L66 37L62 41L57 35L52 40L47 35L42 41L37 36L33 41L29.500 38.500Z" fill="{L}"/>'+line('M42 27L41 53','M50 26V53.500','M58 27L59 53','M34 30L32 52','M66 30L68 52',c=D))+a.brows('#B87408')
    return a,s+a.cel('M21 36C23 17 36 9.500 50 9.500C64 9.500 77 17 79 36L74.500 38C71 24 61 18 50 18C39 18 29 24 25.500 38Z','#2F6BFF','#1D46BD',-1,-2)+f'<circle cx="28" cy="25" r="3" fill="#fff" stroke="{INK}" stroke-width="1.300"/>'
def tie():
    a=A(); H,D='#E2622B','#A63A10'
    bd='M27 52C27.500 66 29 78 36 86C41 91 46 93 50 93C54 93 59 91 64 86C71 78 72.500 66 73 52C70 60 66.500 65.500 61 67.500C57 65 53 65.500 50 68C47 65.500 43 65 39 67.500C33.500 65.500 30 60 27 52Z'
    s=bg('#FFD3B0','#FFAE72','t')+suit(a,'#5B6B92','#364265')+a.cel('M30 87L38 85L41 105H28ZM70 87L62 85L59 105H72Z','#8B5E3C','#5E3B22',-1,-1)+a.face('b')+st('M36 31C40 27.500 45 26 50 26',2.200,'#FFF1E2')+a.eyes(('#1D6B5C','#6FE3C6'),'open',False)+a.nose(SK['b'][1])+a.blush('#F0705A')+a.cel(bd,H,D,extra=line('M34 70C36 78 39 84 43 89','M66 70C64 78 61 84 57 89','M44 77C45 83 47 88 49 91','M56 77C55 83 53 88 51 91',c=D))+a.brows(H,'bold')
    return a,s+f'<path d="M44.500 72C47.500 74 52.500 74 55.500 72C55 77 53 79 50 79C47 79 45 77 44.500 72Z" fill="#8E1F37" stroke="{INK}" stroke-width="1.200"/><path d="M45.500 72.700C48 74 52 74 54.500 72.700L54 74.600H46Z" fill="#fff"/><circle cx="22.500" cy="65.500" r="2.400" fill="#FFC928" stroke="{INK}" stroke-width="1.200"/>'
def mo():
    a=A(); H,D,L='#35B8A6','#137668','#A4F1E4'
    fr='M24.500 60C20 48 21 40 25 33L75 33C79 40 80 48 75.500 60C75 72 77 82 82 90C74 86 70 74 70 54C66 50 63 46 61.500 42C57 49 48 53.500 36 55C38 52.500 39 50 39.500 47.500C36.500 50 33.500 52 30.500 53.500C30.500 72 26 86 18 90C23 82 25 72 24.500 60Z'
    s=bg('#D8C6FF','#B493FF','m')+a.cel('M20 48C18 66 14 84 8 98H92C86 84 82 66 80 48Z',D,'#0C5249')+suit(a,'#5B2FB5','#3B1C80')+a.face('a','M22 34H78V50C62 46 38 46 22 50Z')+a.blush()+a.eyes(('#6B21A8','#D79BFF'))+a.nose(SK['a'][1])+a.mouth('smirk')+a.cel(fr,H,D,extra=f'<path d="M26 45L31 41L35 46L40 40L45 45L52 39L58 43L62 39L68 44L74 41V34H26Z" fill="{L}" opacity=".55"/>'+line('M44 36C43 42 41 47 39.500 47.500','M60 36C60 40 61 41 61.500 42',c=D))+a.brows(D,'up')
    s+=a.cel('M1 37C10 28 28 25 50 25C72 25 90 28 99 37C92 43 72 40 50 40C28 40 8 43 1 37Z','#6D3FD1','#43229A',0,-3)+a.cel('M26 30C32 22 36 12 40 3C50 -4 66 -2 78 6C70 7 66 10 68 16C70 22 72 26 74 30C60 34 40 34 26 30Z','#6D3FD1','#43229A',extra=line('M44 6C44 14 42 22 38 30','M56 4C56 14 58 22 62 30',c='#43229A',w=1))+a.cel('M30 23.500C42 27.500 58 27.500 71 23.500L74 30.500C60 34.500 40 34.500 26 30.500Z','#FFC928','#D9920A',-1,-1.500)+f'<rect x="44.500" y="23.500" width="11" height="9.500" rx="1.500" fill="none" stroke="{INK}" stroke-width="3.400"/><rect x="44.500" y="23.500" width="11" height="9.500" rx="1.500" fill="none" stroke="#fff" stroke-width="1.300"/>'
    return a,s
def yuan():
    a=A(); H,D='#5A3A2A','#38221A'
    fr='M27 54C25 36 35 25 50 25C65 25 75 36 73 54C71 50 69 46.500 67.500 43C62 48 52 49 44 45C40 49 35 51 31 51C29.500 52 28 53 27 54Z'
    s=bg('#8FA6F5','#6C86E8','u').replace('</g>','</g><g fill="#fff"><circle cx="12" cy="14" r="1.500"/><circle cx="90" cy="24" r="1.200"/><circle cx="7" cy="46" r="1"/><circle cx="93" cy="58" r="1.500"/></g>',1)
    s+=suit(a,'#fff','#CBD4E6')+a.cel('M50 5C76 5 91 25 91 49C91 71 77 88 50 88C23 88 9 71 9 49C9 25 24 5 50 5Z','#fff','#CBD4E6')+a.cel('M50 15C70 15 82 29 82 49C82 67 72 82 50 82C28 82 18 67 18 49C18 29 30 15 50 15Z','#24305E','#161E42',3,3)
    s+=f'<g transform="translate(50 52) scale(.86) translate(-50 -54)"><g {a.clip("M50 5C78 5 88 25 88 49C88 72 75 84 50 84C25 84 12 72 12 49C12 25 22 5 50 5Z")}>'+a.face('c',fr)+a.blush('#E8604F')+a.eyes(('#5A2E08','#F0A94E'),'open',False)+a.nose(SK['c'][1])+a.mouth('open')+a.cel(fr,H,D,extra=line('M50 26C46 32 44 38 44 45','M58 27C62 32 66 38 67.500 43',c=D))+a.brows(D)+'</g></g>'
    s+=st('M25 42C27 31 34 24 44 21.500',3,'#fff','none','opacity=".85"')+st('M72 70C75 66 77 61 77.500 56',2,'#fff','none','opacity=".6"')
    for x,c in((5,'#FF5A4A'),(85,'#FF5A4A')): s+=f'<rect x="{x}" y="42" width="10" height="17" rx="4" fill="{c}" stroke="{INK}" stroke-width="1.700"/>'
    return a,s+a.cel('M24 86C36 93 64 93 76 86L78 93C64 101 36 101 22 93Z','#FF5A4A','#B5301D',-1,-1.500)
def chuan():
    a=A(); H,D,L='#8E6A4A','#5C4029','#C9A27E'
    fr='M25.500 56C23 47 23 40 26 34H74C77 40 77 47 74.500 56C73.500 51 72 47 70 44C56 47 44 47 30 44C28 47 26.500 51 25.500 56Z'
    s=bg('#A9D8F5','#6DBCEB','v')+suit(a,'#24407F','#152755')+a.cel('M36 85L50 99L64 85L58 105H42Z','#fff','#D5DDEA',-1,-1)+f'<circle cx="29" cy="95" r="1.800" fill="#FFC928" stroke="{INK}"/><circle cx="71" cy="95" r="1.800" fill="#FFC928" stroke="{INK}"/>'+a.face('b','M24 34H76V47C62 43 38 43 24 47Z')+a.eyes(('#14506B','#6FD6F0'),'calm',False)+a.nose(SK['b'][1])
    s+=a.cel(fr,H,D)+a.brows(D,'bold')+a.cel('M27.500 56C28 68 32 76 38 80C42 83.500 46 85.500 50 85.500C54 85.500 58 83.500 62 80C68 76 72 68 72.500 56C70 63 66 67.500 61 68.500C57 66 53 66.500 50 68.500C47 66.500 43 66 39 68.500C34 67.500 30 63 27.500 56Z',H,D,extra=line('M36 72C38 77 41 80 44 82','M64 72C62 77 59 80 56 82',c=D))+f'<path d="M45.500 72.500H54.500C54 75.500 52.500 77 50 77C47.500 77 46 75.500 45.500 72.500Z" fill="#8E1F37" stroke="{INK}" stroke-width="1.200"/>'
    s+=a.cel('M22 27C10 22 13 8 28 6C42 2 58 2 72 6C87 8 90 22 78 27C62 31 38 31 22 27Z','#fff','#CBD4E6',extra=st('M24 13C30 10 38 9 44 9',1.800,'#fff'))+a.cel('M23 24C40 29 60 29 77 24L77 34C60 38 40 38 23 34Z','#24407F','#152755',-1,-2)+a.cel('M21 33C36 38 64 38 79 33C82 37 78 41.500 72 42C58 44 42 44 28 42C22 41.500 18 37 21 33Z','#1B2C57','#0F1A38',0,-3)
    return a,s+f'<circle cx="50" cy="24" r="6.500" fill="#FFC928" stroke="{INK}" stroke-width="1.500"/>'+st('M50 20V28M46.500 25C47 27.500 48.500 28.300 50 28.300C51.500 28.300 53 27.500 53.500 25M48 22H52',1.200)
def tao():
    a=A(); H,D,L='#FF7FB2','#D4427F','#FFD0E2'
    tail='M22 34C10 30 1 42 3 60C4 74 9 84 6 95C14 92 20 84 20.500 74C22 62 20 50 27 42Z'
    fr='M25 58C19 30 33 12 50 12C67 12 81 30 75 58C74.500 64 74 67 73 70C71 64 70 58 70 53C67 50 65 46.500 64 43C61 48 57 51.500 53 53C53.500 50 53 47.500 52 45C48 50 41 54 34 55C36 52 37 49.500 37 47C34 50 31.500 52 30 53C30 58 29 64 27 70C26 67 25.500 64 25 58Z'
    s=bg('#B8F0E6','#7ADFCD','p')+two(a.cel(tail,H,D,extra=line('M20 40C10 46 8 60 12 78','M23 42C15 52 14 64 15 82',c=D)+st('M8 48C6 55 6.500 62 8 70',1.800,L)))+suit(a,'#fff','#D5DDEA')+a.cel('M36 85L50 96L64 85L68 89L50 104L32 89Z','#FF5A9A','#C22A6A',-1,-1)+a.face('a',fr)+a.blush()+a.eyes(('#A21C5B','#FF9CCB'))+a.nose(SK['a'][1])+a.mouth('open')
    s+=a.cel(fr,H,D,extra=f'<path d="M29 36C33 27 41 22.500 50 22.500C59 22.500 67 27 71 36L68 40L64 34L60 38L55 31L50 37L45 31L40 38L36 34L32 40Z" fill="{L}"/>'+line('M50 13V23','M52 45C52 40 51 36 50 34','M64 43C64 38 62 34 60 32','M37 47C37 42 39 37 41 34',c=D))+a.brows(D,'up')
    return a,s+two(f'<path d="M22 27L12 22V34L22 31ZM24 27L31 19L35 29L25 32Z" fill="#8B5CF6" stroke="{INK}" stroke-width="1.500" stroke-linejoin="round"/><circle cx="23.500" cy="29" r="3" fill="#C4B0FF" stroke="{INK}" stroke-width="1.300"/>')
def tan():
    a=A(); H,D='#2F2A3C','#1B1725'
    fr='M25 58C22 48 23 41 26 35H74C77 41 78 48 75 58C74 53 72.500 49 70 45C66 49 61 50 57 46C50 51 40 51 31 47C28 50 26 54 25 58Z'
    s=bg('#EBD9B8','#D6B67C','q')+suit(a,'#C79A5E','#8F6632')+a.cel('M38 84L24 88L34 105L50 97ZM62 84L76 88L66 105L50 97Z','#DDB47A','#A67A40',-1,-1.500)+a.face('a','M24 35H76V48C62 44 38 44 24 48Z')+a.eyes(('#3A2A5E','#A78BFA'),'calm',False)+a.nose(SK['a'][1])+a.mouth('smirk')+a.cel(fr,H,D)+a.brows(D,'bold')
    s+=a.cel('M4 36C12 27 30 25 50 25C70 25 88 27 96 36C92 43 72 39 50 39C28 39 8 43 4 36Z','#8A5A34','#58351B',0,-3)+a.cel('M24 30C22 16 28 5 38 6C44 7 46 10 50 10C54 10 56 7 62 6C72 5 78 16 76 30C60 34 40 34 24 30Z','#8A5A34','#58351B',extra=line('M50 10C49 14 49 17 50 20',c='#58351B',w=1.200))+a.cel('M23.800 23C40 27 60 27 76.200 23L76 31C60 35 40 35 24 31Z','#2F2A3C','#1B1725',-1,-1.500)
    return a,s+f'<g transform="translate(75 72) rotate(-38)"><rect x="-2.600" y="9" width="5.200" height="17" rx="2.600" fill="#6D4A2D" stroke="{INK}" stroke-width="1.500"/><circle r="10" fill="rgba(190,235,255,.55)" stroke="{INK}" stroke-width="4.400"/><circle r="10" fill="none" stroke="#FFC928" stroke-width="1.800"/></g>'+st('M69 71C69.500 67.500 71.500 65.500 74.500 65',1.600,'#fff')
def he():
    a=A(); C,D,L='#FF8A2B','#C9560A','#FFC48F'; H,HD='#2B2430','#17131C'
    t='M23 44C15 26 26 6 50 6C74 6 85 26 77 44C73 38 64 33 50 27C36 33 27 38 23 44Z'
    bd='M27 54C27 68 29 78 37 85C42 90 46 92 50 92C54 92 58 90 63 85C71 78 73 68 73 54C70 62 66 67 61 68.500C57 66 53 66.500 50 68.500C47 66.500 43 66 39 68.500C34 67 30 62 27 54Z'
    s=bg('#FFE7A8','#FFCB52','r')+suit(a,'#1E5AA8','#123A70')+a.face('c','M22 28H78V44C64 38 36 38 22 44Z')+a.eyes(('#4A2A0C','#C98A3C'),'open',False)+a.nose(SK['c'][1])+a.cel(bd,H,HD,extra=line('M35 72C37 79 40 84 44 88','M65 72C63 79 60 84 56 88','M45 78C46 84 47 88 49 91','M55 78C54 84 53 88 51 91',c='#5A4E66'))+f'<path d="M45 72.500C48 74 52 74 55 72.500C54.500 76 52.500 77.500 50 77.500C47.500 77.500 45.500 76 45 72.500Z" fill="#8E1F37" stroke="{INK}" stroke-width="1.200"/>'+a.brows(HD,'bold')
    return a,s+a.cel(t,C,D,extra=line('M24 38C32 26 40 18 56 9','M27 41C36 31 46 24 66 13','M36 34C46 28 58 24 75 22','M76 38C70 28 64 22 52 15',c=D,w=1.200)+st('M24 27C27 18 34 12 42 10',2,L))+f'<path d="M50 17L55 23L50 30L45 23Z" fill="#22C3A6" stroke="{INK}" stroke-width="1.500" stroke-linejoin="round"/>'+st('M48 22L50 19.500',1.200,'#fff')
def lan():
    a=A(); H,D,L='#2B2A44','#15142A','#6C6AA8'
    back='M18 50C14 22 32 7 50 7C68 7 86 22 82 50C82 68 84 84 87 100H13C16 84 18 68 18 50Z'
    fr='M24 58C18 28 32 11 50 11C68 11 82 28 76 58C75.500 70 76 82 78 94C72 88 70 72 70 51C56 53 44 53 30 51C30 72 28 88 22 94C24 82 24.500 70 24 58Z'
    s=bg('#FFC9C9','#FF9D9D','l')+a.cel(back,D,'#0B0A18')+suit(a,'#E11D48','#9A1030')+a.cel('M34 86L52 100L66 85L70 89L54 105H48L30 90Z','#fff','#E8D5DA',-1,-1)+a.face('a',fr)+a.blush()+a.eyes(('#5B1230','#F07A9E'))+a.nose(SK['a'][1])+a.mouth()+a.cel(fr,H,D,extra=f'<path d="M27 34C33 26 41 23 50 23C59 23 67 26 73 34V39C66 33 59 31 50 31C41 31 34 33 27 39Z" fill="{L}"/>'+line('M41 12L38 52','M50 11V52.500','M59 12L62 52','M34 16L31 51','M66 16L69 51',c=D))+a.brows(D)
    fl=''.join(f'<circle cx="{75+5*c:.1f}" cy="{27+5*d:.1f}" r="4.200" fill="#fff" stroke="{INK}" stroke-width="1.300"/>' for c,d in((0,-1),(.95,-.31),(.59,.81),(-.59,.81),(-.95,-.31)))
    return a,s+fl+''.join(f'<circle cx="{75+4.300*c:.1f}" cy="{27+4.300*d:.1f}" r="3.600" fill="#FFE1EA"/>' for c,d in((0,-1),(.95,-.31),(.59,.81),(-.59,.81),(-.95,-.31)))+f'<circle cx="75" cy="27" r="3" fill="#FFC928" stroke="{INK}" stroke-width="1.200"/>'
def po():
    a=A(); C,D,L='#D9DEEE','#9AA6C4','#fff'
    B=[(50,10,9),(33,18,9.500),(67,18,9.500),(23,31,9),(77,31,9),(19,46,8),(81,46,8),(22,58,6.500),(78,58,6.500)]; F=[(33,36,6.500),(43,31,7.500),(55,31,7.500),(66,36,6.500)]
    def puff(P,f=''): return ''.join(f'<circle cx="{x}" cy="{y}" r="{r+1.500}" fill="{INK}"/>' for x,y,r in P)+f+''.join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{C}"/>'+st(f'M{x-r*.45:.1f} {y+r*.35:.1f}A{r*.55:.1f} {r*.55:.1f} 0 1 1 {x+r*.45:.1f} {y+r*.25:.1f}',1.100,D)+st(f'M{x-r*.62:.1f} {y-r*.25:.1f}A{r*.7:.1f} {r*.7:.1f} 0 0 1 {x-r*.1:.1f} {y-r*.68:.1f}',1.400,L) for x,y,r in P)
    g=lambda c,w:f'<g fill="none" stroke="{c}" stroke-width="{w}"><path d="M30 52C36 49 44 50 47.500 54C48 62 45 67 39 67C32 67 29 60 30 52ZM70 52C64 49 56 50 52.500 54C52 62 55 67 61 67C68 67 71 60 70 52ZM47.500 55C49 54 51 54 52.500 55"/></g>'
    s=bg('#CFEBC3','#9FD78A','o')+puff(B,f'<path d="M24 26C30 14 70 14 76 26L80 52H20Z" fill="{C}"/>')+suit(a,'#8B5CF6','#5B32C0')+a.face('a','M26 26H74V42C62 38 38 38 26 42Z')+a.blush()+a.eyes(None,'happy')+a.nose(SK['a'][1])+a.mouth()+st('M31.500 62.500L29.500 64M68.500 62.500L70.500 64',1,SK['a'][1])+puff(F)+a.brows('#7F8BAB','up')
    return a,s+g(INK,2.800)+g('#E0457B',1.300)+''.join(f'<circle cx="{x}" cy="{y}" r="2.700" fill="#fff" stroke="{INK}" stroke-width="1.200"/>' for x,y in((36,88),(41,91),(47,92.500),(53,92.500),(59,91),(64,88)))
def peng():
    a=A(); H,D,L='#8BE04E','#4C9A1B','#DDFBB8'
    m='M36 40C34 30 32 24 26 20C31 20 34 19 36 17C35 11 35 7 32 1C38 3 42 4 45 3C48 0 50 -2 54 -5C55 0 58 3 62 4C66 4 69 4 73 3C70 8 69 12 70 17C73 19 76 20 80 20C74 25 70 32 66 42C62 40 59 38 57 35C54 41 48 45 42 47C43 44 43 42 42 39C40 40 38 40 36 40Z'
    s=bg('#D9D4F0','#B3A9E2','e')+suit(a,'#2B2A3C','#17162A')+a.cel('M38 84L28 87L40 105L49 97ZM62 84L72 87L60 105L51 97Z','#46445E','#2B2A3C',-1,-1)+a.face('b',m,'<path d="M20 20H34V52C31 50 29 50 27 54L20 60ZM80 20H67V52C69 50 71 50 73 54L80 60Z" fill="#6B8F4E"/>')+a.eyes(('#166534','#86EFAC'),'calm')+a.nose(SK['b'][1])+a.mouth('smirk')+a.cel(m,H,D,extra=f'<path d="M36 22L42 14L45 20L51 10L54 17L60 9L62 16L68 12L66 24L61 21L58 27L52 21L48 29L43 23L39 29Z" fill="{L}"/>'+line('M46 4C46 14 44 26 42 39','M56 0C58 12 58 24 57 35',c=D))+a.brows('#2F6B12','bold')
    return a,s+''.join(f'<circle cx="{x}" cy="{y}" r="1.700" fill="none" stroke="{INK}" stroke-width="2.600"/><circle cx="{x}" cy="{y}" r="1.700" fill="none" stroke="#E8ECF5" stroke-width="1.100"/>' for x,y in((23,63.500),(21.500,58),(77,63.500)))
def yi():
    a=A(); H,D,L='#6A4636','#42281D','#B98A72'
    back='M21 48C18 22 33 9 50 9C67 9 82 22 79 48C80 58 81 66 77 73C71 76 66 74 64 70H36C34 74 29 76 23 73C19 66 20 58 21 48Z'
    fr='M24 58C18 30 32 12 50 12C68 12 82 30 76 58C75 62 74 65 73 67C71 62 70 57 70 52C62 50 54 45 50 37C46 45 38 50 30 52C30 57 29 62 27 67C26 65 25 62 24 58Z'
    s=bg('#BFEDE6','#84DACD','i')+a.cel(back,D,'#2C1911')+suit(a,'#fff','#D0D9E8')+a.cel('M38 84.500L50 97L62 84.500L58 105H42Z','#6FD3C7','#3A9A8E',-1,-1)+st('M34 86C33 96 37 101 42 103M66 86C67 94 66 98 64 101',4)+st('M34 86C33 96 37 101 42 103M66 86C67 94 66 98 64 101',1.800,'#5B6B92')+a.face('c',fr)+a.blush('#D9564A')+a.eyes(('#3A1D10','#C07A45'))+a.nose(SK['c'][1])+a.mouth()+a.cel(fr,H,D,extra=f'<path d="M27 36C31 28 38 24 46 23L43 31L39 29L35 35L32 33L29 40ZM54 23C62 24 69 28 73 36L71 40L67 33L64 36L60 29L57 31Z" fill="{L}"/>'+line('M49 13C42 20 34 34 30 52','M51 13C58 20 66 34 70 52',c=D))+a.brows(D)
    return a,s+st('M22 31C32 25 68 25 78 31',5.500)+st('M22 31C32 25 68 25 78 31',2.800,'#5B6B92')+f'<circle cx="50" cy="24" r="8" fill="#E8ECF5" stroke="{INK}" stroke-width="1.700"/><circle cx="50" cy="24" r="4" fill="#9FD0F0" stroke="{INK}" stroke-width="1.200"/>'+st('M45 22C45.500 20 47 18.800 49 18.500',1.300,'#fff')
def lion():
    a=A(); C,D,L='#FFBE55','#DB8717','#FFE3A6'; import math
    pts=[(50+ (43 if i%2==0 else 36.500)*math.cos(math.radians(i*11.250-90)),52+(43 if i%2==0 else 36.500)*math.sin(math.radians(i*11.250-90))) for i in range(32)]
    mane='M'+f'{pts[0][0]:.1f} {pts[0][1]:.1f}'+''.join(f'Q{(pts[i-1][0]*.5+pts[i][0]*.5-50)*1.030+50:.1f} {(pts[i-1][1]*.5+pts[i][1]*.5-52)*1.030+52:.1f} {pts[i][0]:.1f} {pts[i][1]:.1f}' for i in range(1,32))+'Z'
    s=bg('#BFE3FF','#8CCBFF','L')+torso(a,C,D)+a.cel(mane,'#D9632A','#9C3A0E',extra=''.join(st(f'M{50+33*math.cos(math.radians(t)):.1f} {52+33*math.sin(math.radians(t)):.1f}L{50+39*math.cos(math.radians(t)):.1f} {52+39*math.sin(math.radians(t)):.1f}',1,'#9C3A0E') for t in range(-170,180,20)))
    s+=two(a.cel('M26 36C19 31 20 21 28 19C35 18 40 23 40 29Z',C,D,-1,-1.500)+'<path d="M29 32C25 29 26 24 30 23.500C33.500 23 36 26 36 29Z" fill="#FFE3C8"/>')
    s+=a.cel('M50 26C67 26 78 37 78.500 54C79 71 66 82 50 82C34 82 21 71 21.500 54C22 37 33 26 50 26Z',C,D,extra='<path d="M50 60C58 60 65 65 65 72C65 80 58 84 50 84C42 84 35 80 35 72C35 65 42 60 50 60Z" fill="#FFF3DC"/>'+two(st('M29 42C32 36 36 32.500 41 31',1.700,L)))
    return a,s+blush()+eyes(a,('#7A4B00','#FFD23F'),'open',1.050,-1)+two(st('M31 44.500C34 42.500 38 42.500 41 44',1.800,D))+nose('#8E3B1F',-1)+mouth(True,-1.500)
def koala():
    a=A(); C,D,L='#A8B3C9','#6F7C99','#DDE4F0'
    s=bg('#D9F0B0','#AEDD6A','K')+torso(a,C,D)
    s+=two(a.cel('M24 48C8 52 0 38 5 25C10 12 28 11 35 25Z',C,D,-1.500,-2)+'<path d="M22 42C13 44 8 36 11 28C14 20 24 19 29 28C27 33 24 38 22 42Z" fill="#FFE1EA"/><path d="M9 40L12 37M8 34L12 33M13 45L15 41" stroke="#fff" stroke-width="1.500" stroke-linecap="round"/>')
    s+=a.cel(ROUND,C,D,extra='<path d="M33 78C38 73 62 73 67 78C64 86 58 89 50 89C42 89 36 86 33 78Z" fill="#fff"/>'+two(st('M25 41C29 33 35 29 42 27.500',1.800,L)))
    return a,s+blush()+eyes(a,('#3A2A5E','#A78BFA'),'open',1,-2)+a.cel('M50 56C54.500 56 56.500 60 56.500 65C56.500 71 54 74 50 74C46 74 43.500 71 43.500 65C43.500 60 45.500 56 50 56Z','#46415E','#2B2640',-1.500,-1.500)+st('M46.500 62C47 60 48 59 49.500 59',1.400,'#9C96BC')+st('M44 78C46 80.500 54 80.500 56 78',1.400)
def wolf():
    a=A(); C,D,L='#6E7FA8','#445277','#B4C1E2'
    s=bg('#D5DBF2','#A9B5E0','w')+torso(a,C,D)+scarf(a,'#7C5CFF','#4C2FD1')
    s+=ear(a,'M20 50C13 35 13 20 18 5C30 11 39 19 45 28Z',C,D,'M22 39C18.500 30 18.500 22 21.500 15C28.500 19 33.500 24 37 29Z','#39425F')
    w='<path d="M8 59C18 57 25 62 31 67C38 70 42 66 45 60L48 40L50 34L52 40L55 60C58 66 62 70 69 67C75 62 82 57 92 59L88 78L60 90H40L12 78Z" fill="#fff"/><path d="M64 88C73 84 81 74 85 62L92 60V80L70 92Z" fill="#CFD8E8"/>'
    s+=a.cel(HEAD,C,D,extra=w+two(st('M26 40C29 33 34 28.500 40 27',1.800,L)))
    return a,s+eyes(a,('#8A6A00','#FFE14D'),'calm',1.100)+two(st('M29 47C33 45.500 38 46.500 42 49',2,D))+nose()+mouth()
def monkey():
    a=A(); C,D,L='#8A5636','#573018','#C48E67'
    s=bg('#FFE79A','#FFCE3F','M')+torso(a,C,D)
    s+=two(a.cel('M20 62C8 64 3 55 5 46C7 37 17 35 23 42Z',C,D,-1.500,-2)+'<path d="M18 57C11 58 9 52 10.500 47C12 42 17 42 20 46Z" fill="#FFD3B0"/>')
    f='M50 38C45 31 32 31 27 40C23 48 26 56 28 61C22 68 26 78 34 82C44 87 56 87 66 82C74 78 78 68 72 61C74 56 77 48 73 40C68 31 55 31 50 38Z'
    s+=a.cel('M50 16C54 12 58 12 60 14C58 15 57 17 57 19C74 22 83 36 83 54C83 74 70 87 50 87C30 87 17 74 17 54C17 36 28 20 50 19C49 18 49 17 50 16Z',C,D,extra=f'<path d="{f}" fill="#FFDDBE"/><path d="M66 82C74 78 78 68 72 61C74 56 77 48 73 40C74 54 70 74 34 82C44 87 56 87 66 82Z" fill="#F0BC94"/>'+two(st('M24 37C28 30 34 26 40 25',1.700,L)))
    return a,s+blush()+eyes(a,('#3A1D10','#C07A45'),'open',1,-2)+st('M47.500 65.500L48.300 66.500M52.500 65.500L51.700 66.500',1.600)+st('M37 71C43 77 57 77 63 71',1.500)+f'<path d="M44 74.200C48 75.500 52 75.500 56 74.200C55.500 79 53 81 50 81C47 81 44.500 79 44 74.200Z" fill="#8E1F37" stroke="{INK}" stroke-width="1.200"/><path d="M47 79C49 77.500 51 77.500 53 79C52 80.300 51 80.700 50 80.700C49 80.700 48 80.300 47 79Z" fill="#FF8A8A"/>'
def raccoon():
    a=A(); C,D,L='#A7AFC4','#6D7692','#DDE2EE'; K='#343249'
    s=bg('#C7F0DC','#8ADDB5','R')+torso(a,C,D)
    s+=ear(a,'M17 46C10 34 11 18 20 11C31 13 39 20 43 29Z',C,D,'M21 37C17 29 17 21 22 17C28 19 33 24 36 30Z','#fff')
    w='<path d="M50 21C54 30 54 40 58 46C68 40 82 42 92 56L90 66C80 70 70 74 62 70C57 66 55 62 50 62C45 62 43 66 38 70C30 74 20 70 10 66L8 56C18 42 32 40 42 46C46 40 46 30 50 21Z" fill="#fff"/>'+two(f'<path d="M46 52C40 46 30 47 24 53C19 58 14 61 11 62C16 68 28 72 36 69C43 66 47 60 46 52Z" fill="{K}"/>')+f'<path d="M50 24C51.500 32 51.500 42 51 50H49C48.500 42 48.500 32 50 24Z" fill="{K}"/><ellipse cx="50" cy="74" rx="14" ry="10" fill="#fff"/>'
    s+=a.cel(HEAD,C,D,extra=w+two(st('M27 38C30 32 34 28.500 39 27',1.800,L)))
    return a,s+eyes(a,('#0E5A7A','#7CE0FF'),'open',1.050)+nose()+mouth(True)
def chick():
    a=A(); C,D,L='#FFD84A','#E8A413','#FFF3B8'
    s=bg('#FFC9D6','#FF9DB6','k')+torso(a,C,D)
    s+=a.cel('M50 20C46 14 45 9 47 4C51 6 53 9 54 12C57 9 61 7 65 8C64 12 61 16 57 20Z',C,D,-1,-1)
    s+=a.cel('M50 18C71 18 86 34 86 55C86 60 87 63 90 66C86 67 84 68.500 82 71C76 81 64 87.500 50 87.500C36 87.500 24 81 18 71C16 68.500 14 67 10 66C13 63 14 60 14 55C14 34 29 18 50 18Z',C,D,extra=two(st('M22 42C26 33 33 27 41 25',2.200,L)))
    s+=two('<ellipse cx="25" cy="69" rx="6" ry="3.600" fill="#FFA35C" opacity=".8"/>')+eyes(a,('#4A2A0C','#B5713A'),'open',1.100,-2)
    return a,s+a.cel('M50 60C55 61 59 64 61 67C58 69 54 70 50 70C46 70 42 69 39 67C41 64 45 61 50 60Z','#FF9430','#D9660A',-1,-1.500,1.400)+f'<path d="M41 68.500C46 71 54 71 59 68.500C57.500 74 54 77 50 77C46 77 42.500 74 41 68.500Z" fill="#8E1F37" stroke="{INK}" stroke-width="1.300" stroke-linejoin="round"/><path d="M46 75C48 73 52 73 54 75C53 76.300 51.500 76.800 50 76.800C48.500 76.800 47 76.300 46 75Z" fill="#FF8A8A"/>'
def hedgehog():
    a=A(); import math; C,D='#7A5A48','#4A3328'
    pts=[(50+(45 if i%2==0 else 36)*math.cos(math.radians(150+i*10)),54+(47 if i%2==0 else 38)*math.sin(math.radians(150+i*10))) for i in range(25)]
    q='M'+'L'.join(f'{x:.1f} {y:.1f}' for x,y in pts)+'L70 90H30Z'
    pts2=[(50+(37 if i%2==0 else 29)*math.cos(math.radians(160+i*10)),54+(38 if i%2==0 else 30)*math.sin(math.radians(160+i*10))) for i in range(23)]
    s=bg('#D6E8FF','#A6CBFF','H')+torso(a,'#F7DDBF','#D9AE84')+a.cel(q,C,D)+st('M'+'L'.join(f'{x:.1f} {y:.1f}' for x,y in pts2),1.500,'#B08E78')
    s+=two(a.cel('M26 46C18 42 17 33 23 30C30 28 35 33 35 39Z','#D9AE84','#A9784E',-1,-1.500)+'<path d="M27 42C22.500 39.500 22.500 35.500 25.500 34.500C28.500 33.700 31 36 31.500 39Z" fill="#FFC9B8"/>')
    s+=a.cel('M50 37C56 32 66 33 72 40C79 48 81 58 78 67C73 81 62 87.500 50 87.500C38 87.500 27 81 22 67C19 58 21 48 28 40C34 33 44 32 50 37Z','#FFEBD3','#E3BC94')
    return a,s+two('<ellipse cx="28" cy="70" rx="5" ry="3.200" fill="#FF9C8A" opacity=".75"/>')+eyes(a,('#3A1D10','#C07A45'),'open',1.050)+nose()+mouth()
def sheep():
    a=A(); B=[(50,15,11),(34,19,10.500),(66,19,10.500),(21,30,10),(79,30,10),(14,44,9),(86,44,9),(15,58,8.500),(85,58,8.500),(20,71,8.500),(80,71,8.500),(31,81,8.500),(69,81,8.500)]
    s=bg('#C4EBFF','#8CD6FA','S')+torso(a,'#fff','#CFD8E8')+''.join(f'<circle cx="{x}" cy="{y}" r="{r+1.500}" fill="{INK}"/>' for x,y,r in B)+'<path d="M22 28C30 14 70 14 78 28L86 56L74 84H26L14 56Z" fill="#fff"/>'+''.join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="#fff"/>'+st(f'M{x-r*.3:.1f} {y+r*.55:.1f}A{r*.6:.1f} {r*.6:.1f} 0 0 0 {x+r*.6:.1f} {y-r*.1:.1f}',1.300,'#C3CDE2') for x,y,r in B)
    s+=two(a.cel('M26 50C16 46 8 49 5 56C10 63 20 63 28 59Z','#F2C9AE','#C9936F',-1,-1.500)+'<path d="M23 53.500C17 51.500 12 53 9.500 56C13 59 19 59.500 24 57.500Z" fill="#FFB3B3"/>')
    s+=a.cel('M50 33C65 33 74 42 74 56C74 73 63 87 50 87C37 87 26 73 26 56C26 42 35 33 50 33Z','#FFE3CF','#E8B595')
    F=[(38,32,7.500),(50,28.500,8.500),(62,32,7.500)]
    s+=''.join(f'<circle cx="{x}" cy="{y}" r="{r+1.500}" fill="{INK}"/>' for x,y,r in F)+''.join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="#fff"/>'+st(f'M{x-r*.3:.1f} {y+r*.55:.1f}A{r*.6:.1f} {r*.6:.1f} 0 0 0 {x+r*.6:.1f} {y-r*.1:.1f}',1.300,'#C3CDE2') for x,y,r in F)
    return a,s+blush()+eyes(a,None,'happy',1)+nose('#E07A86')+mouth()
def dragon():
    a=A(); C,D,L='#22B8A0','#0E7466','#9BF2E2'
    s=bg('#FFD2B8','#FFA777','D')+torso(a,C,D)
    s+=two(a.cel('M30 30C24 22 20 12 22 2C31 5 39 14 41 25Z','#FFE9B8','#D9AE5C',-1,-1.500,extra=line('M24 11C28 12 32 11 34 9','M27 19C31 20 35 18 37.500 15',c='#C79A48',w=1.100)))
    s+=two(a.cel('M19 46C10 42 5 34 5 25C11 26 13 28 15 30C15 27 16 24 18 22C24 26 28 32 30 38Z','#FF7A45','#C7431A',-1,-1.500))
    s+=a.cel('M46 27L50 13L54 27ZM40 29L42 19L47 27ZM60 29L58 19L53 27Z','#FF7A45','#C7431A',-1,-1)
    s+=a.cel(HEAD,C,D,extra='<path d="M50 63C60 60 70 64 71 72C71 81 61 88 50 88C39 88 29 81 29 72C30 64 40 60 50 63Z" fill="#FFF0CF"/>'+line('M33 79C42 82 58 82 67 79','M38 84C46 86 54 86 62 84',c='#E3C48A',w=1.100)+two(st('M26 40C29 33 34 28.500 40 27',1.800,L)+f'<path d="M18 52Q20.500 55.500 23 52M16 58Q18.500 61.500 21 58M22 58Q24.500 61.500 27 58" fill="none" stroke="{D}" stroke-width="1.200" stroke-linecap="round"/>'))
    return a,s+blush()+eyes(a,('#8A2B00','#FFC24D'),'open',1.080,-1)+st('M44.500 66.500C45 68 46.500 68 47 67M55.500 66.500C55 68 53.500 68 53 67',1.800)+st('M39 73.500C44 77.500 56 77.500 61 73.500',1.500)+f'<path d="M42.500 75.500L44 79L46 76.500ZM57.500 75.500L56 79L54 76.500Z" fill="#fff" stroke="{INK}" stroke-width="1" stroke-linejoin="round"/>'
def axolotl():
    a=A(); C,D,L='#FFAFC8','#E56F99','#FFDFE9'
    s=bg('#BCEBF7','#7FD6EC','X')+torso(a,C,D)
    g=lambda x,y,r,l:f'<g transform="translate({x} {y}) rotate({r})">'+a.cel(f'M0 5C-{l*.3:.0f} 6 -{l*.8:.0f} 4 -{l} -3C-{l*.7:.0f} -2 -{l*.65:.0f} -2 -{l*.62:.0f} -5C-{l*.4:.0f} -3 -{l*.35:.0f} -4 -{l*.3:.0f} -6C-{l*.2:.0f} -4 -3 -4 0 -4Z','#F0457F','#A81E52',-1,-1.500,1.500)+'</g>'
    s+=two(g(22,40,32,24)+g(17,53,6,20)+g(20,66,-18,21))
    s+=a.cel('M50 22C72 22 86 36 87 55C88 74 72 86.500 50 86.500C28 86.500 12 74 13 55C14 36 28 22 50 22Z',C,D,extra=two(st('M23 42C27 34 34 29 41 27.500',2.200,L))+''.join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="#F08FB0"/>' for x,y,r in((44,32,1.600),(51,29.500,2),(58,33,1.400),(30,47,1.300),(72,45,1.500))))
    return a,s+two('<ellipse cx="25" cy="69" rx="5.500" ry="3.400" fill="#F0457F" opacity=".45"/>')+eyes(a,('#3A1D4E','#B07CF0'),'open',1.050,-1)+st('M34 70C40 77 45 75 50 72C55 75 60 77 66 70',1.700)+a.cel('M45 74.500C47 74 49 73 50 72C51 73 53 74 55 74.500C54.500 79 52.500 81 50 81C47.500 81 45.500 79 45 74.500Z','#FF7A9A','#B8325A',-1,-1,1.200)
def hamster():
    a=A(); C,D,L='#F2B368','#C47A2C','#FFE0B0'
    s=bg('#E0D0FF','#BBA0FF','Z')+torso(a,C,D)
    s+=two(a.cel('M20 38C12 30 13 18 22 15C31 13 37 20 37 28Z',C,D,-1.500,-2)+'<path d="M23 32C18 27 19 21 24 20C29 19 32 23 32 28Z" fill="#FFB3A8"/>')
    s+=a.cel('M50 21C66 21 79 31 81 46C88 52 91 62 87 71C82 82 67 87.500 50 87.500C33 87.500 18 82 13 71C9 62 12 52 19 46C21 31 34 21 50 21Z',C,D,extra='<path d="M50 22C53 32 52 42 54 50C58 58 66 52 76 52C90 54 92 66 86 76L60 90H40L14 76C8 66 10 54 24 52C34 52 42 58 46 50C48 42 47 32 50 22Z" fill="#fff"/><path d="M60 88C76 86 88 76 88 60L94 66L84 84L64 92Z" fill="#DDD6E8"/>'+two(st('M27 39C30 33 35 29 40 27.500',1.700,L)))
    return a,s+two('<ellipse cx="23" cy="69" rx="6" ry="3.800" fill="#FF9C9C" opacity=".7"/>')+eyes(a,('#2A1420','#7A4458'),'open',1.050,-1)+nose('#FF8FA3',-1)+mouth(False,-1)+a.cel('M47 78.500H53V83C53 84.500 47 84.500 47 83Z','#fff','#DDD6E8',-.5,-.5,1.100)+st('M50 78.500V84',.9)
def elephant():
    a=A(); C,D,L='#8FB0DC','#5678AD','#CFE0F7'
    s=bg('#FFDCA8','#FFBE63','E')+torso(a,C,D)
    s+=two(a.cel('M30 32C18 20 2 24 -2 42C-5 60 6 76 20 74C28 72 30 62 30 54Z',C,D,-1.500,-2)+'<path d="M25 38C17 30 7 33 4.500 44C2.500 57 10 67 18.500 65.500C24 64 25 56 25 50Z" fill="#FFC2CF"/>')
    s+=a.cel('M50 17C67 17 78 29 78 46C78 58 74 66 66 71C62 74 61 78 61 83C61 92 58 97 52 98C46 98 42 94 42 89C42 86 44 84 46.500 84C46 80 42 76 34 71C26 66 22 58 22 46C22 29 33 17 50 17Z',C,D,extra=two(st('M28 37C31 29 36 25 42 23.500',2,L))+line('M44 70C49 71.500 54 71.500 58 70','M46 76C50 77 55 77 59 75.500','M47 82C51 83 56 83 60 81.500',c=D,w=1.200))
    return a,s+two('<ellipse cx="29.500" cy="63" rx="4" ry="2.600" fill="#FF8FA3" opacity=".7"/>')+eyes(a,('#1F3A6B','#7FB4FF'),'open',1,-7)+two(a.cel('M37 72.500C35 77 34 81 35 85C38.500 84 41 80 41.500 75.500Z','#fff','#D9D2C4',-.5,-1,1.400))
PEOPLE=[k for k in W if k not in B]+['ning','tie','mo','yuan','chuan','tao','tan','he','lan','po','peng','yi']
ANIMALS=list(B)+['lion','koala','wolf','monkey','raccoon','chick','hedgehog','sheep','dragon','axolotl','hamster','elephant']
for k in PEOPLE+ANIMALS:
    if k not in W: W[k]=globals()[k]
if __name__=='__main__':
    row=lambda ks: ''.join('<div style="display:flex;gap:14px;align-items:center;margin-bottom:12px">'+''.join(pic(k,z) for k in r)+'</div>' for r in(ks[12:18],ks[18:]) for z in(190,))+''.join('<div style="display:flex;gap:14px;align-items:center;margin-bottom:12px">'+''.join(pic(k,z) for k in ks[12:])+'</div>' for z in(44,28,18))
    open(S+'/more.html','w').write(f'<meta charset=utf-8><body style="margin:0"><div style="background:#fff;padding:18px">{row(PEOPLE)}{row(ANIMALS)}</div>')
    subprocess.run([glob.glob(os.path.expanduser('~/.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))[0],'--no-sandbox','--hide-scrollbars','--force-device-scale-factor=2','--window-size=1256,1120',f'--screenshot={S}/more.png','file://'+S+'/more.html'],stderr=subprocess.DEVNULL)
