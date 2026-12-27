"""Google Play 그래픽(앱 아이콘 512×512, 그래픽 이미지 1024×500 한국어·영어)을 docs/play/ 에 만든다.

    pip install cairosvg
    python3 scripts/play-graphics.py

종 모양은 android/app/src/main/res/drawable/ic_launcher_foreground.xml, 배경색은 themes.xml 의 ic_background 와 같다.
한국어 글꼴은 WenQuanYi Zen Hei 로 그렸다. 다른 한글 글꼴이 있으면 KO_FONT 를 바꿔 다시 만든다.
"""
import os
import cairosvg

KO_FONT = os.environ.get("KO_FONT", "WenQuanYi Zen Hei")
BELL = "M24,44a4,4 0 0 0 4,-4h-8a4,4 0 0 0 4,4zM36,32V22c0,-6.2 -3.2,-11.2 -9,-12.6V8a3,3 0 0 0 -6,0v1.4C15.2,10.8 12,15.8 12,22v10l-4,4v2h32v-2l-4,-4z"
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "docs", "play")


def svg(tag1, tag2, font, card_app, card_title, card_body):
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="500" viewBox="0 0 1024 500">
<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#245C8F"/><stop offset="1" stop-color="#163A5C"/></linearGradient></defs>
<rect width="1024" height="500" fill="url(#g)"/>
<g transform="translate(64 120)">
 <rect width="96" height="96" rx="22" fill="#FFFFFF" fill-opacity="0.12"/>
 <g transform="translate(48 48) scale(1.55) translate(-24 -26)"><path fill="#fff" d="{BELL}"/></g>
</g>
<text x="64" y="292" font-family="Inter" font-weight="700" font-size="64" fill="#fff">noti-bridge</text>
<text x="66" y="346" font-family="{font}" font-size="26" fill="#DCE8F5">{tag1}</text>
<text x="66" y="382" font-family="{font}" font-size="26" fill="#DCE8F5">{tag2}</text>
<!-- phone -->
<g transform="translate(604 90)">
 <rect width="150" height="300" rx="22" fill="#0E2740" stroke="#9FC2E6" stroke-width="4"/>
 <rect x="16" y="40" width="118" height="44" rx="8" fill="#fff"/>
 <rect x="26" y="52" width="60" height="8" rx="4" fill="#1F4E79"/>
 <rect x="26" y="66" width="96" height="7" rx="3.5" fill="#9AA9B8"/>
 <rect x="16" y="94" width="118" height="44" rx="8" fill="#fff" fill-opacity="0.35"/>
 <rect x="16" y="148" width="118" height="44" rx="8" fill="#fff" fill-opacity="0.2"/>
</g>
<!-- arrows -->
<g fill="none" stroke="#9FC2E6" stroke-width="5" stroke-linecap="round" stroke-linejoin="round">
 <path d="M768 200 H800"/><path d="M790 190 l10 10 l-10 10"/>
 <path d="M800 240 H768"/><path d="M778 230 l-10 10 l10 10"/>
</g>
<!-- pc -->
<g transform="translate(810 130)">
 <rect width="190" height="130" rx="10" fill="#0E2740" stroke="#9FC2E6" stroke-width="4"/>
 <rect x="78" y="130" width="34" height="22" fill="#9FC2E6"/>
 <rect x="56" y="150" width="78" height="8" rx="4" fill="#9FC2E6"/>
 <rect x="62" y="60" width="118" height="56" rx="8" fill="#fff"/>
 <text x="72" y="78" font-family="{font}" font-size="12" font-weight="700" fill="#1F4E79">{card_app}</text>
 <text x="72" y="95" font-family="{font}" font-size="12" fill="#22313F">{card_title}</text>
 <text x="72" y="109" font-family="{font}" font-size="11" fill="#6B7C8D">{card_body}</text>
</g>
</svg>'''
ICON = f'''<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 108 108">
<rect width="108" height="108" fill="#1F4E79"/>
<g transform="translate(54 54) scale(1.45) translate(-24 -26)"><path fill="#FFFFFF" d="{BELL}"/></g>
</svg>'''


def main():
    os.makedirs(OUT, exist_ok=True)
    cairosvg.svg2png(bytestring=ICON.encode(), write_to=os.path.join(OUT, "icon-512.png"), output_width=512, output_height=512)
    ko = svg("폰 알림을 PC에서 보고 답장하세요.", "한쪽에서 지우면 양쪽에서 사라집니다.", KO_FONT, "메신저", "민지", "내일 3시 괜찮아?")
    en = svg("Phone notifications on your PC.", "Clear one, and it\u2019s gone on both.", "Inter", "Messenger", "Minji", "Free at 3 tomorrow?")
    for name, s in (("feature-graphic-ko.png", ko), ("feature-graphic-en.png", en)):
        cairosvg.svg2png(bytestring=s.encode(), write_to=os.path.join(OUT, name), output_width=1024, output_height=500)


if __name__ == "__main__":
    main()
